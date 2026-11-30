use std::collections::HashMap;

use anyhow::Result;
use universal_mcp_client::UniversalSqliteMcpClient;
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
        .unwrap_or_else(|| "http://127.0.0.1:3006".to_string());

    let client = UniversalSqliteMcpClient::new(&base_url);

    // 1. Server info & Database model
    let info = client.server_info().await?;
    println!(
        "Connected to {} v{} | DB: {} | tables: {} | allow_write: {}",
        info.server_name, info.server_version, info.database_path, info.table_count, info.allow_write
    );

    // 2. Resources
    let resources = client.list_resources().await?;
    println!("\nResources count: {}", resources.len());
    let sample = client.read_resource("sqlite://table/drivers/sample").await?;
    println!(
        "Sample from sqlite://table/drivers/sample:\n{}",
        serde_json::to_string_pretty(&sample.content)?
    );

    // 3. Prompts (built-in + custom from config.json)
    let prompts = client.list_prompts().await?;
    println!("\nAvailable prompts:");
    for p in &prompts {
        println!("  - {} ({:?}): {}", p.name, p.arguments, p.description);
    }

    let rendered_prompt = client
        .get_prompt(
            "f1_driver_standings",
            HashMap::from([("season_year".to_string(), "2024".to_string())]),
        )
        .await?;
    println!(
        "\nRendered custom prompt 'f1_driver_standings':\n{}",
        rendered_prompt.messages[1].content
    );

    // 4. Tools (read_query + paginated_query)
    let tools = client.list_tools().await?;
    println!("\nAvailable tools:");
    for t in &tools {
        println!(
            "  - {} (mutating={}, enabled={}): {}",
            t.name, t.mutating, t.enabled, t.description
        );
    }

    let top_constructors = client
        .read_query(
            "SELECT c.name, SUM(r.points) AS total_points
             FROM results r
             JOIN constructors c ON r.constructor_id = c.constructor_id
             GROUP BY c.constructor_id
             ORDER BY total_points DESC
             LIMIT 3",
            Some(3),
        )
        .await?;
    println!(
        "\n=== Top 3 Constructors ({} ms) ===\n{}",
        top_constructors.duration_ms,
        serde_json::to_string_pretty(&top_constructors.rows)?
    );

    let paged_races = client
        .paginated_query(
            "SELECT race_id, year, round, name FROM races ORDER BY year DESC, round ASC",
            Some(1),
            Some(3),
        )
        .await?;
    println!(
        "\n=== Paginated Races Page {} (has_more={}, next_page={:?}) ===\n{}",
        paged_races.page,
        paged_races.has_more,
        paged_races.next_page,
        serde_json::to_string_pretty(&paged_races.rows)?
    );

    Ok(())
}