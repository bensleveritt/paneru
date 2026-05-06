//! `paneru rpc` — bidirectional stdio↔socket bridge for MCP hosts.
//!
//! Connects to the running daemon's `/tmp/paneru.socket` and forwards NDJSON
//! lines between stdin/stdout and the socket. The daemon's existing JSON-RPC
//! surface (initialize, tools/*, resources/*) is MCP-compatible, so an MCP
//! host launching `paneru rpc` as its server gets the same protocol surface
//! that other paneru-native clients use over the socket.
//!
//! Strict stdout discipline: only NDJSON lines from the daemon go to stdout.
//! Connection errors, parse errors, and shutdown messages all go to stderr.
//! Tracing already writes to stderr via `tracing_subscriber::fmt`, so logs
//! cannot pollute the JSON-RPC channel.
//!
//! Lifecycle: the bridge exits when stdin EOF (host disconnected), socket
//! disconnect (daemon died), or unrecoverable I/O error. Daemon-not-running
//! is fatal — paneru rpc does NOT spin up a daemon, so the host gets a clean
//! "daemon is not running" message on stderr and exit code 1.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::thread;
use std::time::Duration;

use tracing::debug;

use crate::errors::{Error, Result};

const SOCKET_PATH: &str = "/tmp/paneru.socket";
const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(500);
const CONNECT_MAX_ATTEMPTS: u32 = 3;

/// Run the bridge until stdin or the socket signals end-of-stream.
pub fn run() -> Result<()> {
    let stream = connect_with_retry()?;

    // First-byte demux on the daemon expects `{` to switch into JSON-RPC mode.
    // The MCP host will send `initialize` as its first line, which already
    // starts with `{`, so no priming is needed.

    let read_stream = stream
        .try_clone()
        .map_err(|err| Error::IO(format!("cloning socket for reader: {err}")))?;

    // Reader thread: socket → stdout (server-pushed lines: responses + future
    // notifications).
    let reader_handle = thread::spawn(move || socket_to_stdout(read_stream));

    // Main thread: stdin → socket. When stdin EOF, the writer half of the
    // socket is dropped, which signals the daemon's per-connection thread to
    // exit, which closes the read half, which makes the reader thread exit.
    if let Err(err) = stdin_to_socket(stream) {
        debug!("rpc bridge: stdin pump exited with: {err}");
    }

    // Wait for reader to finish so we don't lose pending output.
    let _ = reader_handle.join();
    Ok(())
}

fn connect_with_retry() -> Result<UnixStream> {
    let mut last_err = None;
    for attempt in 1..=CONNECT_MAX_ATTEMPTS {
        match UnixStream::connect(SOCKET_PATH) {
            Ok(stream) => return Ok(stream),
            Err(err) => {
                last_err = Some(err);
                if attempt < CONNECT_MAX_ATTEMPTS {
                    thread::sleep(CONNECT_RETRY_DELAY);
                }
            }
        }
    }
    let detail = last_err
        .map(|e| e.to_string())
        .unwrap_or_else(|| "unknown connect failure".into());
    eprintln!(
        "paneru rpc: cannot connect to daemon at {SOCKET_PATH}: {detail}\n\
         the daemon is not running; start it with `paneru launch` or `paneru start`."
    );
    Err(Error::IO(format!("connect to {SOCKET_PATH}: {detail}")))
}

fn stdin_to_socket(mut stream: UnixStream) -> Result<()> {
    let stdin = io::stdin();
    let mut stdin = stdin.lock();
    let mut line = String::new();
    loop {
        line.clear();
        let read = stdin
            .read_line(&mut line)
            .map_err(|err| Error::IO(format!("stdin read: {err}")))?;
        if read == 0 {
            // EOF — tell the daemon we're done by half-closing the write side.
            let _ = stream.shutdown(std::net::Shutdown::Write);
            return Ok(());
        }
        if line.trim().is_empty() {
            continue;
        }
        stream
            .write_all(line.as_bytes())
            .map_err(|err| Error::IO(format!("socket write: {err}")))?;
        if !line.ends_with('\n') {
            stream
                .write_all(b"\n")
                .map_err(|err| Error::IO(format!("socket write: {err}")))?;
        }
        stream
            .flush()
            .map_err(|err| Error::IO(format!("socket flush: {err}")))?;
    }
}

fn socket_to_stdout(stream: UnixStream) -> Result<()> {
    let reader = BufReader::new(stream);
    let stdout = io::stdout();
    let mut stdout = stdout.lock();
    for line in reader.lines() {
        match line {
            Ok(line) => {
                stdout
                    .write_all(line.as_bytes())
                    .map_err(|err| Error::IO(format!("stdout write: {err}")))?;
                stdout
                    .write_all(b"\n")
                    .map_err(|err| Error::IO(format!("stdout write: {err}")))?;
                stdout
                    .flush()
                    .map_err(|err| Error::IO(format!("stdout flush: {err}")))?;
            }
            Err(err) => {
                debug!("rpc bridge: socket read error: {err}");
                break;
            }
        }
    }
    Ok(())
}
