use anyhow::{Context, Result};
use gds_neo4j_analytics::{
    check_gds_available, connect_neo4j, drop_gds_graph_if_exists, fetch_host_analytics,
    project_traffic_graph, run_fastrp_write, run_louvain_write, run_pagerank_write,
    summarize_analytics, GdsEnvConfig,
};
use std::env;

fn arg_value(flag: &str) -> Option<String> {
    let args: Vec<String> = env::args().collect();
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cfg = GdsEnvConfig::from_env();
    let split_filter = arg_value("--split");

    let neo = connect_neo4j(&cfg)
        .await
        .with_context(|| format!("failed to connect to Neo4j at {}", cfg.uri))?;

    let gds_version = check_gds_available(&neo)
        .await
        .context("Neo4j GDS plugin check failed")?;
    println!("Connected to Neo4j db '{}' (GDS v{gds_version})", cfg.database);

    let proj = project_traffic_graph(&neo, &cfg.graph_name, split_filter.as_deref()).await?;
    println!(
        "Projected GDS graph '{}' (nodes={}, rels={}, {} ms)",
        proj.graph_name, proj.node_count, proj.relationship_count, proj.project_millis
    );

    let pr_written = run_pagerank_write(&neo, &cfg.graph_name).await?;
    let lv_written = run_louvain_write(&neo, &cfg.graph_name).await?;

    let fastrp_executed = if cfg.run_fastrp {
        match run_fastrp_write(&neo, &cfg.graph_name, cfg.fastrp_dim).await {
            Ok(fr_written) => {
                println!(
                    "GDS write complete: PageRank={pr_written}, Louvain={lv_written}, FastRP={fr_written} (dim={})",
                    cfg.fastrp_dim
                );
                true
            }
            Err(err) => {
                println!(
                    "GDS write complete: PageRank={pr_written}, Louvain={lv_written} (FastRP skipped: {err})"
                );
                false
            }
        }
    } else {
        println!("GDS write complete: PageRank={pr_written}, Louvain={lv_written}");
        false
    };

    let rows = fetch_host_analytics(&neo, split_filter.as_deref()).await?;
    let report = summarize_analytics(
        &cfg.graph_name,
        split_filter.as_deref(),
        fastrp_executed,
        &rows,
        cfg.top_k,
    );

    println!(
        "\nTop {} hosts by PageRank (total={}, communities={}):",
        report.top_pagerank.len(),
        report.total_hosts,
        report.community_count
    );
    for (i, h) in report.top_pagerank.iter().enumerate() {
        println!(
            "  {}. {:<20} pr={:.6} comm={} attack={:.0} gcn={} sage={}",
            i + 1,
            h.name,
            h.pagerank,
            h.louvain_community,
            h.label_attack,
            h.gcn_prob.map(|v| format!("{v:.4}")).unwrap_or_else(|| "-".into()),
            h.sage_prob.map(|v| format!("{v:.4}")).unwrap_or_else(|| "-".into()),
        );
    }

    println!("\nTop communities by attack count:");
    for c in report.communities.iter().take(5) {
        println!(
            "  comm={:<5} hosts={:<4} attacks={:<3} avg_pr={:.6}",
            c.community_id, c.host_count, c.attack_count, c.avg_pagerank
        );
    }

    // Clean up temporary GDS projection in memory
    drop_gds_graph_if_exists(&neo, &cfg.graph_name).await?;
    Ok(())
}
