# Residual Review Findings — fix/rpc-workspace-number-base

Source run: `ce-code-review mode:agent` against base `0bac7a2`, for
`docs/plans/2026-08-04-001-fix-rpc-workspace-index-base-plan.md`.

Lenses applied: correctness, project-standards, testing, api-contract,
agent-native, reliability, adversarial. Review ran inline rather than via
persona subagents, per a standing instruction in the invoking session not to
dispatch agents; no cross-model adversarial peer ran, so the adversarial lens
carries no independent corroboration.

Three findings were applied during the run and are not listed here (a
`paneru://strip/{workspace_id}` naming inconsistency in `docs/RPC.md`, a missing
upper-boundary test, and a missing `send_to` old-argument rejection test).

## No sink — recorded here

- **P3 · `src/rpc/tools.rs` · `parse_call` silently ignores unknown arguments.**
  `{"number": 2, "index": 5}` is accepted, uses `number`, and discards `index`
  without a warning. Every tool's `inputSchema` declares
  `additionalProperties: false`, but nothing enforces that server-side — the
  dispatch arms only read the keys they know. This is a pre-existing pattern
  across all 17 tools, not introduced by this change, but it is most likely to
  bite during the `index` → `number` transition: a client that sends both
  arguments gets no signal that one was dropped. Worth a general
  `additionalProperties` check at the dispatch boundary rather than a
  workspace-specific fix.

- **P3 · `src/rpc/schema.rs` · no protocol version bump for a breaking argument
  change.** The `initialize` response advertises
  `_paneruProtocol: "paneru-rpc/1"`. Renaming a required tool argument breaks
  that contract without changing the advertised version. Defensible here because
  the whole RPC surface is unmerged and unreleased (recorded as assumption A1 in
  the plan), so no client can be depending on it. Flagged so the decision is
  conscious rather than accidental: if the surface ships before another breaking
  change lands, the next one needs a bump.

## Settled-decision conflict — proceeded and flagged

- **KTD2 departs from the literal wording of issue #2.** The issue and the
  invoking brief both specified that the tool should "accept a 1-based `index`".
  Research during planning found the codebase already assigns meaning to the
  suffix: `*_index` is 0-based (`paneru://strip.virtual_index`) and `*_number`
  is 1-based (`virtual_workspace_number`). Keeping the name `index` while
  flipping its base would have violated that convention and silently redirected
  every existing caller — `{"index": 1}` would move from VW2 to VW1 with no
  error.

  **Routed as:** proceeded-and-flagged, not a blocker. The rename preserves the
  settled *intent* (the write surface matches the 1-based read surface) and
  converts a silent behaviour change into a loud
  `missing or non-integer 'number'` failure. The conflict call-out is recorded
  on KTD2 in the plan and repeated in the PR description.

## Verification deviations — pre-existing, disclosed

- **`cargo fmt --check` is not clean.** `main` carries 12 formatting violations,
  including one inside `src/rpc/tools.rs` itself (the untouched
  `window.next_display` arm). This change introduces none. Not fixed here
  because it would add unrelated churn to a focused PR.

- **`cargo test` is not fully green.** 188 pass, 1 fails:
  `config::test_config_defaults` asserts `border_radius()` is `Auto` but gets
  `Value(10.0)`. Reproduced identically on clean `main` in a throwaway worktree,
  so it is pre-existing and unrelated.

- **`tests::interaction::test_mid_strip_insertion_preserves_window_x` is flaky.**
  It failed once under the parallel suite, then passed 3/3 in isolation and 3/3
  across subsequent full-suite runs. Not caused by this change, but worth
  knowing the suite has at least one order-dependent test.

Neither deviation affects CI: `.github/workflows/rust.yml` runs only
`cargo build --release` — no fmt, no clippy, no tests.
