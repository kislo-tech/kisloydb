# kisloydb-derive

Derive macros for the **experimental** [`kisloydb`](https://crates.io/crates/kisloydb) fork — not the official YDB SDK.

```rust
use kisloydb::{Value, YdbEnum};

#[derive(YdbEnum)]
#[ydb(rename_all = "snake_case")]
enum Status {
    Active,
    #[ydb(rename = "done_ok")]
    Done,
}
```

Re-exported from `kisloydb`. See [docs](https://docs.rs/kisloydb-derive).
