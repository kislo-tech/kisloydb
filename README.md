# kisloydb

Experimental YDB Rust client. A Kislotech playground fork — **not** the official SDK, **not** production support.

For real work, use [`ydb`](https://crates.io/crates/ydb) from [ydb-platform/ydb-rs-sdk](https://github.com/ydb-platform/ydb-rs-sdk). This repo exists to try ideas (auth, enums, chrono, column store, …) without waiting on upstream.

[crates.io](https://crates.io/crates/kisloydb) · [docs](https://docs.rs/kisloydb) · [examples](ydb/examples)

```toml
kisloydb = "0.19.0"
```

```rust
use kisloydb::{ClientBuilder, YdbResult};

#[tokio::main]
async fn main() -> YdbResult<()> {
    let client = ClientBuilder::new_from_connection_string("grpc://localhost:2136/local")?
        .build()
        .await?;

    let mut row = client.query_client().query_row("SELECT 2 + 2 AS n").await?;
    let n: i32 = row.remove_field_by_name("n")?.try_into()?;
    println!("{n}");
    Ok(())
}
```

Expect breaking changes. Semver is best-effort while we experiment.

## You probably want `query_client()`

| you have | you call |
|----------|----------|
| DDL / UPSERT / DELETE | `qc.exec(sql)` |
| one row | `qc.query_row(sql)` |
| a pile of rows | `qc.query_result_set(sql)` |
| a stream | `qc.query(...)` |
| several statements, one tx | `qc.retry_tx(...)` |

`.param("$id", 1_i64)` · `.typed::<T>()` · `#[derive(YdbEnum)]` · `chrono` on by default. User:pass in the DSN works.

## Local YDB

```bash
docker compose up -d
cd ydb && cargo run --example query-service-basic
```

Rust **1.88+**. Integration tests: `YDB_CONNECTION_STRING=... cargo test -- --include-ignored`.
