use anyhow::Result;
use create_tool_client::SqliteToolsClient;
use serde_json::json;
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
        .unwrap_or_else(|| "http://127.0.0.1:3004".to_string());

    let client = SqliteToolsClient::new(&base_url);

    let tools = client.list_tools().await?;
    println!("Available tools at {base_url}:");
    for t in &tools {
        println!(
            "  - {} (mutating={}, write_enabled={}): {}",
            t.name, t.mutating, t.write_enabled, t.description
        );
    }

    let top_drivers = client
        .read_query(
            "SELECT d.forename, d.surname, SUM(r.points) AS total_points
             FROM results r
             JOIN drivers d ON r.driver_id = d.driver_id
             GROUP BY d.driver_id
             ORDER BY total_points DESC
             LIMIT 5",
            Some(5),
        )
        .await?;

    println!(
        "\n=== Top 5 F1 Drivers by Points ({} ms) ===\n{}",
        top_drivers.duration_ms,
        serde_json::to_string_pretty(&top_drivers.rows)?
    );

    let generic_call = client
        .call_tool(
            "read_query",
            json!({
                "sql": "SELECT year, COUNT(*) AS races_count FROM races GROUP BY year ORDER BY year DESC LIMIT 3",
                "max_rows": 3
            }),
        )
        .await?;

    println!(
        "\n=== Generic call_tool('read_query') ===\n{}",
        serde_json::to_string_pretty(&generic_call)?
    );

    Ok(())
}