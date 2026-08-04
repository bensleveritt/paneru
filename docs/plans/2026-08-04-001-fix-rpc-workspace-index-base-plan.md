---
title: "fix: Make workspace.switch_to and workspace.send_to take a 1-based workspace number"
date: 2026-08-04
type: fix
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
depth: standard
origin: "bensleveritt/paneru issue #2"
---

# fix: Make `workspace.switch_to` and `workspace.send_to` take a 1-based workspace number

## Summary

The `workspace.switch_to` and `workspace.send_to` RPC tools take an `index`
argument that is 0-based, while the most prominent field on the read surface,
`virtual_workspace_number`, is 1-based. A client that round-trips a workspace
number from `paneru://focus` into `workspace.switch_to` lands one workspace off.

This plan renames the argument to `number`, makes it 1-based, and rejects values
below 1. The conversion to paneru's internal 0-based `virtual_index` happens at
the RPC boundary only. Internal operations and the keybinding path are untouched.

---

## Problem Frame

Verified live against the running daemon at `0.4.3`:

- `paneru://focus` reports `virtual_workspace_number: 2` for the active workspace.
- `workspace.switch_to { "index": 2 }` does **not** switch to that workspace.
- `workspace.switch_to { "index": 1 }` does.

`src/ecs/workspace.rs:820` and `src/ecs/workspace.rs:903` both render
`target_virtual_index + 1` for the on-screen popup, confirming the internal value
is 0-based. `src/menubar.rs:97` does the same for the menu bar label.

### The read surface is not uniformly 1-based

Research corrected the framing carried in the issue. The codebase already
follows a naming convention, and it is honoured consistently:

| Field | Resource | Base |
|---|---|---|
| `virtual_workspace_number` | `paneru://focus`, `subscribe` stream | 1-based |
| `number` | `paneru://workspaces` | 1-based |
| `virtual_index` | `paneru://strip/{id}` (`src/rpc/schema.rs:59`) | 0-based |

Confirmed live: with VW2 active, `paneru://strip/1` returns `virtual_index: 1`.

So `index` is *correctly named* for a 0-based value. The defect is not that the
tool is wrong in isolation — it is that `index` and `number` sit next to each
other in the same API, differ by one, and the argument name gives a caller no
reason to check which they are holding.

That reframing changes the fix. Redefining `index` as 1-based would fix the
off-by-one while breaking the naming convention and silently changing behaviour
for existing callers. Renaming the argument fixes both and makes the break loud.

### Why it compounds

Fork issue #3 records that an out-of-range index does not error — it spawns a new
layout strip (`src/ecs/workspace.rs:812`). A client that passes the 1-based
number for the *last* workspace is out of range for the 0-based argument, so it
silently creates a stray empty workspace instead of switching. Correcting the
base removes the most likely trigger. The upper-bound rejection itself stays with
issue #3.

---

## Requirements

- **R1** — `workspace.switch_to` accepts a 1-based workspace number that matches
  `virtual_workspace_number` on the read surface.
- **R2** — `workspace.send_to` accepts the same 1-based number, with `follow`
  behaviour unchanged.
- **R3** — A value below 1 is rejected with `-32602 Invalid params` and a message
  naming the field.
- **R4** — The argument name signals its base, so a client written against the
  old surface fails loudly rather than switching to the wrong workspace.
- **R5** — The `inputSchema` and `docs/RPC.md` state the base explicitly.
- **R6** — `Operation::VirtualNumber`, `Operation::VirtualMoveNumber`, the config
  keybinding path, and the popup/menu-bar rendering are unchanged.

---

## Key Technical Decisions

**KTD1 — Convert 1-based to 0-based at the RPC boundary in `src/rpc/tools.rs`.**
*(session-settled: user-approved — chosen over changing `Operation::VirtualNumber`
to be 1-based internally: that match arm is byte-identical to upstream
`origin/main` and also serves the config keybinding path, which must keep working
unchanged.)* Governs R1, R2, R6.

**KTD2 — Rename the argument from `index` to `number` rather than redefining
`index` in place.** Governs R1, R2, R4.

> **Conflict call-out against the settled wording.** Issue #2 and the invoking
> brief say the tool should accept "a 1-based `index`". Research found the
> codebase already assigns meaning to that suffix: `*_index` is 0-based
> (`paneru://strip.virtual_index`) and `*_number` is 1-based
> (`virtual_workspace_number`). Keeping the name `index` while flipping its base
> would violate that convention and would silently redirect every existing
> caller — `{"index": 1}` switches from VW2 to VW1 with no error. Renaming
> preserves the settled *intent* (the write surface matches the 1-based read
> surface) and converts a silent behaviour change into a loud
> `missing or non-integer 'number'` failure. Proceeding on the rename; flagged
> because it departs from the literal wording of the settled decision.

**KTD3 — Reject `number < 1` with `-32602 INVALID_PARAMS`.** `docs/RPC.md:147`
already documents that code for a bad required argument, so no new code is
introduced. Upper-bound range checking is deliberately **not** added here; it is
the subject of fork issue #3. Governs R3.

**KTD4 — Ship no deprecated `index` alias.** `feat/typed-ipc-mcp` is unmerged and
unreleased, so there is no compatibility burden. A bare integer cannot describe
its own base, so accepting both names would make the ambiguity permanent rather
than removing it. Governs R4.

---

## Assumptions

- **A1** — Renaming a tool argument is acceptable because the RPC surface lives
  only on the unmerged `feat/typed-ipc-mcp` lineage. Upstream `origin/main` has
  no `src/rpc` sources, so no released client depends on `index`.
- **A2** — `paneru://strip.virtual_index` keeps its name and its 0-based value.
  It already matches the convention, so it needs no change.

---

## Scope Boundaries

**In scope**
- `workspace.switch_to` and `workspace.send_to` argument name, base, validation.
- Their `inputSchema` entries and tool descriptions.
- `docs/RPC.md` tool catalog rows.
- Inline tests in `src/rpc/tools.rs` and end-to-end tests in `src/tests/rpc_tools.rs`.

**Non-goals**
- `Operation::VirtualNumber` / `VirtualMoveNumber` semantics.
- The config keybinding path (`virtualnum`, `virtualsendnum`).
- Popup and menu-bar rendering.
- `paneru://strip.virtual_index` (per A2).

### Deferred to Follow-Up Work
- Rejecting an out-of-range upper index instead of spawning a workspace — fork
  issue #3.
- Narrowing the `workspace.switch` direction enum — fork issue #1.

---

## Implementation Units

### U1. Convert the workspace index at the RPC boundary

**Goal:** `workspace.switch_to` and `workspace.send_to` take a 1-based `number`
and pass a 0-based value to the `Operation`.

**Requirements:** R1, R2, R3, R4, R5 (schema half). Implements KTD1, KTD2, KTD3, KTD4.

**Dependencies:** none.

**Files:**
- `src/rpc/tools.rs` (modify)

**Approach:**
1. Add a boundary parser that reads the 1-based field, rejects anything below 1
   with `RpcError::invalid_params`, and returns the 0-based value. Keep the
   existing `u32` range guard from `parse_index`.
2. Point the `workspace.switch_to` and `workspace.send_to` dispatch arms at it,
   reading `number` instead of `index`. The `Operation` variants they construct
   are unchanged, per KTD1.
3. Update `number_schema` / `number_with_follow_schema` to name the property
   `number`, set `"minimum": 1`, and carry a description stating that it is the
   1-based workspace number as reported by `virtual_workspace_number`.
4. Update both tool descriptions in `catalog()` — they currently read
   "by zero-based index" at `src/rpc/tools.rs:30` and `:32`.

Retire `parse_index` if nothing else calls it; it is currently used only by these
two arms (`src/rpc/tools.rs:161` and `:169`).

`number_schema` and `number_with_follow_schema` each take a `field: &str`
parameter but have exactly one caller apiece (`src/rpc/tools.rs:30` and `:32`).
Once the field name is no longer varied, that parameter can be dropped and the
property name inlined.

**Patterns to follow:** the existing `parse_direction` / `parse_resize` shape in
the same file — match, map, return `RpcError::invalid_params` with a message that
names the offending input.

**Test scenarios** (inline `mod tests` in `src/rpc/tools.rs`):
- `workspace.switch_to` with `{"number": 1}` produces `Operation::VirtualNumber(0)`.
- `workspace.switch_to` with `{"number": 3}` produces `Operation::VirtualNumber(2)`.
- `workspace.switch_to` with `{"number": 0}` returns `INVALID_PARAMS`.
- `workspace.switch_to` with the old `{"index": 2}` returns `INVALID_PARAMS`,
  proving R4's loud failure rather than a silent off-by-one.
- `workspace.send_to` with `{"number": 3}` produces
  `Operation::VirtualMoveNumber(2, MoveFocus::Follow)`.
- `workspace.send_to` with `{"number": 3, "follow": false}` produces
  `Operation::VirtualMoveNumber(2, MoveFocus::Stay)` — proves the rename did not
  disturb `follow`.
- `workspace.send_to` with `{"number": 0}` returns `INVALID_PARAMS`.
- A `number` above `u32::MAX` still returns `INVALID_PARAMS` (existing guard).
- `catalog()` still lists 17 tools, and both changed schemas declare
  `"minimum": 1` with a `number` property and no `index` property.

Note that the two existing inline tests at `src/rpc/tools.rs:265` and `:274`
assert `{"index": 2}` → `VirtualMoveNumber(2, ..)`. Both must be rewritten, not
merely extended.

**Verification:** `cargo test` passes; a `tools/list` dump shows `number` with
`minimum: 1` on both tools and no remaining `index` property.

---

### U2. Update the end-to-end dispatcher tests

**Goal:** the JSON-RPC plumbing tests exercise the new argument.

**Requirements:** R1, R2.

**Dependencies:** U1.

**Files:**
- `src/tests/rpc_tools.rs` (modify)

**Approach:** `tools_call_workspace_send_to_with_follow_default` at
`src/tests/rpc_tools.rs:100` currently sends `{"index": 3}` and asserts
`VirtualMoveNumber(3, Follow)`. Send `{"number": 3}` and assert
`VirtualMoveNumber(2, Follow)`. Add a rejection case that drives a below-range
value through the dispatcher and asserts the reply is `RpcReply::Err` with
`INVALID_PARAMS`, proving the boundary error survives the transport rather than
only the parser.

**Patterns to follow:** the existing `dispatch` / `last_command` helpers and the
`tools_call_invalid_arguments_returns_invalid_params` shape in the same file.

**Test scenarios:**
- `tools/call` `workspace.send_to` with `{"number": 3}` writes
  `Operation::VirtualMoveNumber(2, MoveFocus::Follow)`.
- `tools/call` `workspace.switch_to` with `{"number": 1}` writes
  `Operation::VirtualNumber(0)`.
- `tools/call` `workspace.switch_to` with `{"number": 0}` replies
  `RpcReply::Err` with `INVALID_PARAMS` and writes no `Event::Command`.

**Verification:** `cargo test` passes with no reference to `"index"` left in
`src/tests/rpc_tools.rs`.

---

### U3. Update the RPC reference document

**Goal:** `docs/RPC.md` describes the argument correctly.

**Requirements:** R5.

**Dependencies:** U1.

**Files:**
- `docs/RPC.md` (modify)

**Approach:** Update the two catalog rows at `docs/RPC.md:132` and `:134` to name
`number` and describe it as the 1-based workspace number. Add a line beneath the
`follow` note stating the convention explicitly: fields named `*_number` are
1-based and match `virtual_workspace_number`; fields named `*_index` (such as
`paneru://strip.virtual_index`) are 0-based. Add a bullet to the tool **Errors**
list covering a workspace number below 1.

**Test expectation: none — documentation only.**

**Verification:** the catalog rows, the convention note, and the error list agree
with the schema emitted by `tools/list`.

---

## Verification Contract

1. `cargo fmt --check` is clean.
2. `cargo clippy` passes with no new warnings — `AGENTS.md` states lints are strict.
3. `cargo test` passes, including the rewritten inline and end-to-end tests.
4. `rg -n '"index"' src/rpc/tools.rs src/tests/rpc_tools.rs` shows occurrences
   **only** inside the tests that assert the old argument is now rejected. No
   occurrence remains in `catalog()`, the schema helpers, or the `parse_call`
   dispatch arms.
5. `rg -i -n 'zero-based' src/rpc/ docs/RPC.md` returns nothing. Note that
   `src/commands.rs:95` and `src/commands.rs:99` keep their "zero-based index"
   doc comments — they describe `Operation::VirtualNumber` and
   `Operation::VirtualMoveNumber`, which stay 0-based per R6. Do not widen this
   gate to all of `src/`.

Do **not** run `cargo install`, `paneru install`, or `paneru restart`. Re-signing
`/Users/benjamin/.local/bin/paneru` drops its macOS Accessibility permission and
kills the user's keybindings. `cargo build` and `cargo test` into `target/` are
fine. *(session-settled: user-directed — chosen over verifying against the live
daemon: the permission loss costs the user their keybindings until re-granted.)*

---

## Definition of Done

- R1 through R6 are satisfied.
- All five Verification Contract gates pass.
- The change is committed on a `jj` bookmark branched from the current working
  copy, pushed to the `fork` remote, and opened as a PR against
  `bensleveritt/paneru` linked to issue #2 — never against `origin`
  (`karinushka/paneru`), where the user has no push access.

---

## Risks & Dependencies

| Risk | Mitigation |
|---|---|
| The rename breaks a client already using `index`. | A1 records that the RPC surface is unmerged and unreleased. The U1 test that asserts `{"index": ...}` now fails loudly is the guard. |
| Reviewers read the rename as scope creep beyond issue #2. | KTD2 carries the conflict call-out and the reasoning; the PR description should repeat it. |
| `parse_index` is used by a future caller and its removal conflicts on rebase. | Check callers before deleting; leaving it in place is acceptable if anything else uses it. |

---

## Sources & Research

- `src/rpc/tools.rs` — tool catalog, schemas, `parse_call`, `parse_index`.
- `src/rpc/schema.rs:59` — `PaneruStripState.virtual_index`, 0-based.
- `src/ecs/workspace.rs:801-826` — `Virtual` / `VirtualNumber` handling.
- `src/ecs/workspace.rs:888-903` — `VirtualMoveNumber` handling.
- `src/menubar.rs:97` — `VW {virtual_index + 1}`.
- `docs/RPC.md:119-148` — tool catalog and error list.
- Live daemon probes at `0.4.3` confirming the off-by-one and the mixed bases.
