use anyhow::{Context, Result};
use gds_kcore::{
    KCoreConfig, KCoreWeightBy, build_traffic_graph, compute_kcore, load_traffic_rows,
    render_kcore_report, write_kcore_chart, write_kcore_report_file,
};

fn main() -> Result<()> {
    let csv_path = "./data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let topo_core = compute_kcore(
        &graph,
        &KCoreConfig {
            weight_by: KCoreWeightBy::Topological,
            min_weight: 1.0,
        },
    );

    let heavy_flow_core = compute_kcore(
        &graph,
        &KCoreConfig {
            weight_by: KCoreWeightBy::FlowCount,
            min_weight: 200.0,
        },
    );

    println!("{}", render_kcore_report(&topo_core, 12));
    println!("\n{}", render_kcore_report(&heavy_flow_core, 12));

    write_kcore_report_file(&topo_core, 25, "kcore_topological.txt")?;
    write_kcore_report_file(&heavy_flow_core, 25, "kcore_flows_min200.txt")?;
    write_kcore_chart(&topo_core, 10, "kcore_topological_top10.png")?;
    write_kcore_chart(&heavy_flow_core, 10, "kcore_flows_min200_top10.png")?;

    Ok(())
}
