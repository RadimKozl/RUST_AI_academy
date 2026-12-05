use anyhow::{Context, Result};
use gds_pagerank::{
    PageRankConfig, PageRankWeightBy, build_traffic_graph, compute_pagerank, load_traffic_rows,
    render_pagerank_report, write_pagerank_chart, write_pagerank_report_file,
};

fn main() -> Result<()> {
    let csv_path = "../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let global_pr = compute_pagerank(
        &graph,
        &PageRankConfig {
            damping: 0.85,
            max_iterations: 300,
            tolerance: 1e-9,
            weight_by: PageRankWeightBy::FlowCount,
            personalization_seeds: Vec::new(),
        },
    )?;

    let attacker_ppr = compute_pagerank(
        &graph,
        &PageRankConfig {
            damping: 0.85,
            max_iterations: 300,
            tolerance: 1e-9,
            weight_by: PageRankWeightBy::AttackCount,
            personalization_seeds: vec!["Ext_Attacker".into()],
        },
    )?;

    println!("{}", render_pagerank_report(&global_pr, 12));
    println!("\n{}", render_pagerank_report(&attacker_ppr, 12));

    write_pagerank_report_file(&global_pr, 25, "pagerank_global.txt")?;
    write_pagerank_report_file(&attacker_ppr, 25, "pagerank_attacker_ppr.txt")?;
    write_pagerank_chart(&global_pr, 10, "pagerank_global_top10.png")?;
    write_pagerank_chart(&attacker_ppr, 10, "pagerank_attacker_ppr_top10.png")?;

    Ok(())
}