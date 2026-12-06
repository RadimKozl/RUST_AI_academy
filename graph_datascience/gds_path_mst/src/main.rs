use anyhow::{Context, Result};
use gds_path_mst::{
    PathWeightBy, ShortestPathConfig, build_traffic_graph, compute_minimum_spanning_tree,
    compute_shortest_path, load_traffic_rows, render_mst_report, render_shortest_path_report,
    write_mst_chart, write_report_file,
};

fn main() -> Result<()> {
    let csv_path = "./data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let sp_flow = compute_shortest_path(
        &graph,
        &ShortestPathConfig {
            source: "Ext_Attacker".into(),
            target: "DB_Server".into(),
            weight_by: PathWeightBy::FlowCount,
            undirected: true,
        },
    )?;

    let sp_attack = compute_shortest_path(
        &graph,
        &ShortestPathConfig {
            source: "Ext_Attacker".into(),
            target: "DB_Server".into(),
            weight_by: PathWeightBy::AttackCount,
            undirected: false,
        },
    )?;

    let mst_flow = compute_minimum_spanning_tree(&graph, PathWeightBy::FlowCount)?;

    let sp_text = format!(
        "{}\n\n{}",
        render_shortest_path_report(&sp_flow),
        render_shortest_path_report(&sp_attack)
    );
    let mst_text = render_mst_report(&mst_flow, 25);

    println!("{sp_text}");
    println!("\n{mst_text}");

    write_report_file(&sp_text, "shortest_paths.txt")?;
    write_report_file(&mst_text, "mst_flow.txt")?;
    write_mst_chart(&mst_flow, 10, "mst_flow_top10.png")?;

    Ok(())
}