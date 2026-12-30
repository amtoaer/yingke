# Yingke (映刻) agent guide

## Working on a change

- Trace the behavior from its owner to its callers and existing tests. Use the [source comparison](docs/SOURCES.md) for data flow and the [integration guide](docs/INTEGRATION.md) for code locations and contracts.
- Briefly describe the smallest patch you intend to make. If a decision would change behavior or architecture outside the request, explain the tradeoff and ask first.
- Edit existing code in place. Preserve unrelated names, formatting, layout, and behavior. Avoid unsolicited fallbacks, compatibility shims, logging, comments, or configuration.
- Finish with the change, the checks you ran, and any remaining uncertainty. If you added no test, briefly say why.

## Workspace and crate boundaries

- `yingke-desktop` builds `yingke`. It owns Rune views, navigation, theme selection, network task coordination, playback sessions, and the Wayland surface bridge.
- `yingke-core` holds shared models, stable media identity, playlist import, playback transitions, and the [private IPC protocol](crates/core/src/ipc.rs).
- `yingke-hongguo` owns source protocols, parsing, routing, timed comments, and stream resolution. The desktop selects a `DramaSource` in [sources.rs](crates/desktop/src/sources.rs).
- `yingke-store` owns the SQLite library, preferences, history, and ordered writes. `yingke-mpv` is a separate executable and the sole owner of libmpv handles.
- Keep Rune in the desktop crate and retain the pinned upstream dependency. Keep domain rules, types, and tests together. Expose a small public API through selective re-exports.
- Start with a private module. A new crate should be independently testable and remove a specific dependency or rebuild. Revisit a split that forces routine edits across crates, extra conversions, or a generic shared crate.

## Proportional engineering

- Reuse the operation that already owns the behavior. Justify new dependencies or abstractions with a concrete correctness need or repeated behavior.
- Keep short, single-use logic inline unless a helper makes an invariant, lifetime, or test boundary clearer. Look for two real callers before extracting similar code. Share the common operation when the surrounding decisions differ.
- Prefer concrete types, direct control flow, and enums for closed sets of choices. Use traits for meaningful contracts and actual variation. Consider compile time and generated code size when choosing generic dispatch.
- Compare hot paths against the direct implementation. Watch allocations, locks, copies, and dispatch per frame. Borrow locally and use owned snapshots or `Arc` when work outlives its caller.
- Measure performance with comparable builds, inputs, output paths, and hardware. Report clean builds, incremental builds, and playback measurements separately.

## Rust style

- Use Rust 2024 and the [workspace toolchain](rust-toolchain.toml). Follow nearby import conventions, import specific items, and let rustfmt handle ordering.
- Prefer early returns, `let ... else`, pattern matching, and let chains when they clarify control flow. Use iterators for transformations and loops for stateful work or streaming.
- Derive routine implementations. Write conversions and validation by hand when they enforce a domain rule. Requested comments should explain a contract, lifetime, or surprising constraint.

## Invariants and errors

- Model independent states independently. A catalogue request may finish during playback. A known episode can still lack a playable stream. Preserve the distinction between a missing episode, an unavailable source, and denied playback.
- Keep typed errors where callers branch on them. In application code using `anyhow`, preserve causes with `context` or `with_context` at I/O and task boundaries. Use `ensure!` or `bail!` for local checks.
- Reserve `expect` and `unwrap` for proven invariants or essential initialization. Handle failures from user input, external data, SQLite, and child processes explicitly.
- Keep diagnostic context separate from Chinese UI messages. Preserve wording in refactors and redact credentials, session data, and temporary stream URLs.

## Async work, Rune, and playback

- [net.rs](crates/desktop/src/net.rs) runs Tokio on a dedicated thread. Deliver updates through the existing channels and Rune waker. Keep blocking work off the UI and async executor. Use the existing workers or `spawn_blocking` as appropriate.
- Give each task an owner. Cancel obsolete work and independently check request IDs and playback sessions before applying results. Dropping a Tokio join handle leaves the task running.
- Each playback worker belongs to one session. Preserve IPC session checks, worker teardown, and frame ownership through Rune's release callback in [bridge.rs](crates/desktop/src/bridge.rs).
- Keep progress, video, and timed comment updates local to the affected view. Reuse stable layout and caches. Draw colors from [theme tokens](assets/themes.json) so every palette remains usable.

## Protocol and data compatibility

- Keep request and response details in the owning source. Validate input at the boundary. Preserve identifier types, field precedence, paging, empty results, and retry rules unless the task changes them.
- Keep the website, the optional [business API](docs/business.openapi.json), and local media distinct. Respect source isolation and authorization errors. Resolve streams on demand and keep temporary playback URLs out of durable history.
- Preserve settings defaults, SQLite schema compatibility, write ordering, and IPC framing. Check both ends of a protocol change. Use stable episode IDs for resume and keep progress scoped to its source.

## Proportional testing

- Test meaningful outcomes and regressions. Skip mechanical accessors, forwarding, and cases already covered at a higher level. Keep previous bug coverage when consolidating tests.
- Place unit tests beside the behavior. Use [desktop state tests](crates/desktop/src/state.rs) for navigation and [the local fixture](tests/contract.py) for interactions across the UI, service, store, and player.
- Prioritize stale results, source selection, seek and resume, duplicate end events, episode gaps, and worker failure. Keep automated playback silent and live network checks explicit. Distinguish fixture results from real catalogue and playback evidence.

## Verification

- Begin with a focused check such as `cargo test --locked -p yingke-core never_resume_wrong_episode`. Establish a baseline before moving code, check each move, and keep behavior changes separate.
- Use `cargo check --locked -p <package> --all-targets` or `cargo test --locked -p <package>` for local changes. Check downstream callers after contract changes. Use `cargo test --locked --workspace` for shared or broad changes.
- For Rust edits, run `cargo clippy --locked -p <package> --all-targets` and `cargo fmt --all -- --check` as appropriate. Review the patch and run `git diff --check`.
- Follow [the test guide](docs/TESTING.md) for the relevant integration suite. Verify which binary the suite actually launches. Normal builds need a sibling `yingke-mpv`. Single-file builds embed the worker from the same build.
- Verify rendering, decoding, and audio timing with the running player. Record the source, episode, decoder, and presentation path when making playback claims.

## Git

- Write commit subjects as `<type>: 中文描述` using conventional types such as `feat`, `fix`, `refactor`, or `chore`.
- Name branches by purpose, for example `fix/episode-resume` or `feat/catalogue-filter`. Check the branch against the requested work before pushing.

## Style reference

Adapted from [Lyrune's agent guide](https://github.com/amtoaer/lyrune/blob/master/AGENTS.md). See [bili-sync at c900777](https://github.com/amtoaer/bili-sync/tree/c900777e78796653fdfb00421879b6a802d1eedd/crates/bili_sync/src) for examples of domain modules, task ownership, and local tests. Follow Yingke's existing conventions and Rune and libmpv lifetimes when the projects differ.
