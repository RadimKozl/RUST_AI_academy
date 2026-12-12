use anyhow::{Context, Result};
use gds_link_prediction::{
    LinkPredictionConfig, build_traffic_graph, compute_link_predictions, load_traffic_rows,
    render_link_prediction_report, write_link_prediction_chart,
    write_link_prediction_report_file, write_random_walk_chart,
};

fn main() -> Result<()> {
    let csv_path = "./data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let cfg = LinkPredictionConfig {
        source_node: "Ext_Attacker".to_string(),
        walks_per_node: 1000,
        max_steps: 4,
        seed: 42,
    };

    let report = compute_link_predictions(&graph, &cfg)?;
    println!("{}", render_link_prediction_report(&report, 12));

    write_link_prediction_report_file(&report, 25, "link_prediction_attacker.txt")?;
    write_link_prediction_chart(&report, 10, "link_prediction_attacker_top10.png")?;
    write_random_walk_chart(&report, 10, "random_walk_attacker_top10.png")?;

    Ok(())
}
