use anyhow::Result;
use sqlite_connection_client::SqliteConnectionClient;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let base_url = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "http://127.0.0.1:3001".to_string());

    let client = SqliteConnectionClient::new(&base_url);
    let health = client.health().await?;
    println!(
        "Connected to {base_url} (status={}, read_only={}, tables={})",
        health.status, health.read_only, health.table_count
    );

    let schema = client.get_schema().await?;
    for t in &schema.tables {
        println!(
            "  - {:24} rows={:7} cols={:2} fks={}",
            t.name,
            t.row_count,
            t.columns.len(),
            t.foreign_keys.len()
        );
    }

    Ok(())
}