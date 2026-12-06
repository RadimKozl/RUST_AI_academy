use anyhow::{Context, Result};
use gds_betweenness_centrality::{
    BetweennessConfig, BetweennessWeightBy, build_traffic_graph, compute_betweenness,
    load_traffic_rows, render_betweenness_report, write_betweenness_chart,
    write_betweenness_report_file,
};

fn main() -> Result<()> {
    let csv_path = "../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let topo_betweenness = compute_betweenness(
        &graph,
        &BetweennessConfig {
            weight_by: BetweennessWeightBy::Uniform,
            normalize: true,
            undirected: true,
        },
    )?;

    let attack_betweenness = compute_betweenness(
        &graph,
        &BetweennessConfig {
            weight_by: BetweennessWeightBy::AttackCount,
            normalize: true,
            undirected: false,
        },
    )?;

    println!("{}", render_betweenness_report(&topo_betweenness, 12));
    println!("\n{}", render_betweenness_report(&attack_betweenness, 12));

    write_betweenness_report_file(&topo_betweenness, 25, "betweenness_topo.txt")?;
    write_betweenness_report_file(&attack_betweenness, 25, "betweenness_attack.txt")?;
    write_betweenness_chart(&topo_betweenness, 10, "betweenness_topo_top10.png")?;
    write_betweenness_chart(&attack_betweenness, 10, "betweenness_attack_top10.png")?;

    Ok(())
}