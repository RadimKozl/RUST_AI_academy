use std::collections::BTreeMap;

use anyhow::Result;
use create_prompt_client::SqlitePromptsClient;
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
        .unwrap_or_else(|| "http://127.0.0.1:3002".to_string());

    let client = SqlitePromptsClient::new(&base_url);
    let prompts = client.list_prompts().await?;
    println!("Available prompts at {base_url}:");
    for p in &prompts {
        println!("  - {} ({}): {}", p.name, p.arguments.join(", "), p.description);
    }

    let empty_args = BTreeMap::new();
    let sys_prompt = client.get_prompt("system_instructions", &empty_args).await?;
    println!("\n=== system_instructions ===\n{}", sys_prompt.prompt);

    let mut schema_args = BTreeMap::new();
    schema_args.insert("focus_table".to_string(), "lap_times".to_string());
    let schema_prompt = client
        .render_prompt("analyze_database_schema", &schema_args)
        .await?;
    println!(
        "\n=== analyze_database_schema (focus=lap_times) ===\n{}",
        schema_prompt.prompt
    );

    Ok(())
}