use std::time::Duration;
use tokio::time::timeout;
use ydb::{ClientBuilder, StaticCredentials, YdbError, YdbResult};

#[tokio::main]
async fn main() -> YdbResult<()> {
    println!("create client...");
    // Static login from DSN userinfo (Go SDK parity) or explicit credentials:
    let client_builder =
        ClientBuilder::new_from_connection_string("grpc://root:1234@localhost:2136/local")?;

    let client = match timeout(Duration::from_secs(3), client_builder.build()).await {
        Ok(res) => res?,
        _ => {
            return Err(YdbError::from("Connection timeout"));
        }
    };

    println!("created\nmake a query...");
    let mut row = client
        .query_client()
        .query_row("SELECT 14 * 3 AS product")
        .await?;
    let product: i32 = row.remove_field_by_name("product")?.try_into()?;

    println!("product: {product}");
    Ok(())
}
