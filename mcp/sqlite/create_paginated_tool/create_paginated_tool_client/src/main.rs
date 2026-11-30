use anyhow::Result;
use create_paginated_tool_client::SqlitePaginatedClient;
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
        .unwrap_or_else(|| "http://127.0.0.1:3005".to_string());

    let client = SqlitePaginatedClient::new(&base_url);

    let tools = client.list_tools().await?;
    println!("Available paginated tools at {base_url}:");
    for t in &tools {
        println!(
            "  - {} (default_page_size={}, max_page_size={}): {}",
            t.name, t.default_page_size, t.max_page_size, t.description
        );
    }

    let sql = "SELECT race_id, driver_id, lap, position, time FROM lap_times ORDER BY race_id DESC, lap ASC";
    let mut current_page: Option<usize> = Some(1);
    let page_size = Some(5);
    let mut pages_fetched = 0;

    while let Some(p) = current_page {
        let resp = client.paginated_query(sql, Some(p), page_size).await?;
        println!(
            "\n=== Page {} (offset={}, rows={}, has_more={}, {} ms) ===\n{}",
            resp.page,
            resp.offset,
            resp.row_count,
            resp.has_more,
            resp.duration_ms,
            serde_json::to_string_pretty(&resp.rows)?
        );
        current_page = resp.next_page;
        pages_fetched += 1;
        if pages_fetched >= 2 {
            break;
        }
    }

    Ok(())
}