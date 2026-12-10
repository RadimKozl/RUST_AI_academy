use anyhow::{Context, Result};
use gds_closeness_harmonic::{
    ProximityConfig, ProximityWeightBy, build_traffic_graph, compute_closeness_harmonic,
    load_traffic_rows, render_proximity_report, write_proximity_chart,
    write_proximity_report_file,
};

fn main() -> Result<()> {
    let csv_path = "./data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let topo_prox = compute_closeness_harmonic(
        &graph,
        &ProximityConfig {
            weight_by: ProximityWeightBy::Uniform,
            undirected: true,
        },
    );

    let flow_prox = compute_closeness_harmonic(
        &graph,
        &ProximityConfig {
            weight_by: ProximityWeightBy::FlowCount,
            undirected: true,
        },
    );

    println!("{}", render_proximity_report(&topo_prox, 12));
    println!("\n{}", render_proximity_report(&flow_prox, 12));

    write_proximity_report_file(&topo_prox, 25, "proximity_uniform.txt")?;
    write_proximity_report_file(&flow_prox, 25, "proximity_flows.txt")?;
    write_proximity_chart(&topo_prox, 10, "proximity_uniform_top10.png")?;
    write_proximity_chart(&flow_prox, 10, "proximity_flows_top10.png")?;

    Ok(())
}