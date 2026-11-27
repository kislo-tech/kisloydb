# Project Brief

## What this is

**kisloydb** is an **experimental Kislotech fork** of [ydb-rs-sdk](https://github.com/ydb-platform/ydb-rs-sdk). It is a playground for SDK ideas (auth/DSN, enums, chrono, column store, tracing, …), not a drop-in replacement for the official [`ydb`](https://crates.io/crates/ydb) crate.

## Goals

- Try ergonomics and features that may later be proposed upstream or kept for Kislotech services.
- Stay roughly compatible with YDB server protobuf/gRPC via `ydb-grpc`.
- Keep the workspace buildable (fmt, clippy, unit tests) while experiments land.

## Non-goals

- **Production support / long-term stability guarantees.** Breaking changes are expected.
- Replacing or competing with the official SDK for general users.
- Hosting the YDB server, docs site, or non-Rust SDKs.
- Treating `ydb-grpc` as a public app API.

## Key constraints

- **Async runtime**: Tokio; public APIs are `async`.
- **Generated code**: protobuf types live in `ydb-grpc`.
- **Integration tests**: need a running YDB; marked `#[ignore]` unless `YDB_CONNECTION_STRING` + `--include-ignored`.
- **CI**: `cargo fmt --check` and workspace clippy (see `techContext.md`).
- **Attribution**: fork of Apache-2.0 upstream; keep LICENSE and clear “not official” wording in public docs.

## Success criteria for agent work

- Public docs and crate metadata keep saying this is experimental.
- Public API changes are intentional; semver is best-effort on a 0.x experiment.
- New code follows existing module / retry / pool patterns unless the experiment is to change them.
- `.agents/context/` stays accurate after significant merges.
