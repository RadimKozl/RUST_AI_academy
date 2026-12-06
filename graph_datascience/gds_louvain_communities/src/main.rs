use anyhow::{Context, Result};
use gds_louvain_communities::{
    LouvainConfig, LouvainWeightBy, build_traffic_graph, compute_louvain, load_traffic_rows,
    render_louvain_report, write_louvain_chart, write_louvain_report_file,
};

fn main() -> Result<()> {
    let csv_path = "./data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let flow_communities = compute_louvain(
        &graph,
        &LouvainConfig {
            weight_by: LouvainWeightBy::FlowCount,
            resolution: 1.0,
            max_passes: 10,
            max_local_sweeps: 50,
            min_gain: 1e-7,
        },
    )?;

    let attack_communities = compute_louvain(
        &graph,
        &LouvainConfig {
            weight_by: LouvainWeightBy::AttackCount,
            resolution: 1.0,
            max_passes: 10,
            max_local_sweeps: 50,
            min_gain: 1e-7,
        },
    )?;

    println!("{}", render_louvain_report(&flow_communities, 12));
    println!("\n{}", render_louvain_report(&attack_communities, 12));

    write_louvain_report_file(&flow_communities, 25, "louvain_flows.txt")?;
    write_louvain_report_file(&attack_communities, 25, "louvain_attacks.txt")?;
    write_louvain_chart(&flow_communities, 10, "louvain_flows_top10.png")?;
    write_louvain_chart(&attack_communities, 10, "louvain_attacks_top10.png")?;

    Ok(())
}