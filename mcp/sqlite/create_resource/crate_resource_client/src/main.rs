use anyhow::Result;
use create_resource_client::SqliteResourcesClient;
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
        .unwrap_or_else(|| "http://127.0.0.1:3003".to_string());

    let client = SqliteResourcesClient::new(&base_url);

    let resources = client.list_resources().await?;
    println!("Available resources at {base_url}:");
    for r in &resources {
        println!(
            "  - {} [{}] ({}): {}",
            r.uri,
            if r.is_template { "template" } else { "static" },
            r.mime_type,
            r.description
        );
    }

    let tables_res = client.read_resource("sqlite://tables").await?;
    println!(
        "\n=== sqlite://tables ===\n{}",
        serde_json::to_string_pretty(&tables_res.contents)?
    );

    let sample_res = client
        .read_resource("sqlite://tables/circuits/sample?limit=3")
        .await?;
    println!(
        "\n=== sqlite://tables/circuits/sample?limit=3 ===\n{}",
        serde_json::to_string_pretty(&sample_res.contents)?
    );

    Ok(())
}