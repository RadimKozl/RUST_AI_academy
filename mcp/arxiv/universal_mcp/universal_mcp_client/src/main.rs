use std::collections::HashMap;

use anyhow::Result;
use universal_mcp_client::ArxivMcpClient;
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
        .unwrap_or_else(|| "http://127.0.0.1:3007".to_string());

    let client = ArxivMcpClient::new(&base_url);

    let categories = client.read_resource("arxiv://categories").await?;
    println!("Categories resource:\n{}", serde_json::to_string_pretty(&categories.content)?);

    let page1 = client
        .paginated_search("cat:cs.AI AND all:agent", Some(1), Some(3))
        .await?;
    println!(
        "\n=== Page 1 (total={}, has_more={}, next_page={:?}, {} ms) ===",
        page1.total_results, page1.has_more, page1.next_page, page1.duration_ms
    );
    for p in &page1.papers {
        println!("  - [{}] {} ({})", p.id, p.title, p.authors.join(", "));
    }

    if let Some(first) = page1.papers.first() {
        let prompt = client
            .get_prompt(
                "summarize_paper",
                HashMap::from([("arxiv_id".to_string(), first.id.clone())]),
            )
            .await?;
        println!("\nPrompt 'summarize_paper' ready with {} messages.", prompt.messages.len());
    }

    Ok(())
}