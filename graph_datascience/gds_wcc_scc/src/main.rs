use anyhow::{Context, Result};
use gds_wcc_scc::{
    build_traffic_graph, compute_scc, compute_wcc, load_traffic_rows, render_component_report,
    write_component_chart, write_component_report_file,
};

fn main() -> Result<()> {
    let csv_path = "./data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let wcc = compute_wcc(&graph);
    let scc = compute_scc(&graph);

    println!("{}", render_component_report(&wcc, 12));
    println!("\n{}", render_component_report(&scc, 12));

    write_component_report_file(&wcc, 25, "wcc_report.txt")?;
    write_component_report_file(&scc, 25, "scc_report.txt")?;
    write_component_chart(&wcc, 10, "wcc_top10.png")?;
    write_component_chart(&scc, 10, "scc_top10.png")?;

    Ok(())
}