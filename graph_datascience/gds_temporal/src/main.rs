use anyhow::{Context, Result};
use gds_temporal::{
    TemporalConfig, active_edges_after_event, analyze_temporal_stream, build_temporal_graph,
    load_traffic_rows, render_temporal_report, write_temporal_chart, write_temporal_report_file,
};

fn main() -> Result<()> {
    let csv_path = "./data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;

    let cfg = TemporalConfig {
        sliding_window_events: 200,
        bucket_size: 250,
    };

    let report = analyze_temporal_stream(&rows, &cfg)?;
    println!("{}", render_temporal_report(&report));

    let graph = build_temporal_graph(&rows);
    let mid = rows.len() / 2;
    println!(
        "Cumulative edges up to event {}: {} (total: {})",
        mid,
        active_edges_after_event(&graph, mid),
        graph.edge_count()
    );

    write_temporal_report_file(&report, "temporal_snapshots.txt")?;
    write_temporal_chart(&report, "temporal_active_edges.png")?;

    Ok(())
}