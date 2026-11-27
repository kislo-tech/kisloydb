# kisloydb

**Experimental fork.** Not affiliated with [ydb-platform](https://github.com/ydb-platform/ydb-rs-sdk). APIs can break. For production, use official [`ydb`](https://crates.io/crates/ydb).

[crates.io](https://crates.io/crates/kisloydb) · [docs](https://docs.rs/kisloydb) · [repo](https://github.com/kislo-tech/ydb-rs-sdk)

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
    let mut row = client.query_client().query_row("SELECT 1 AS n").await?;
    let n: i32 = row.remove_field_by_name("n")?.try_into()?;
    println!("{n}");
    Ok(())
}
```

Prefer `query_client()`. Rust **1.88+**.
