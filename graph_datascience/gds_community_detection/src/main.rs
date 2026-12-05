use anyhow::{Context, Result};
use gds_community_detection::{
    CommunityWeightBy, LabelPropagationConfig, build_traffic_graph, detect_communities_lpa,
    load_traffic_rows, render_community_report, write_community_dot_file,
    write_community_report_file, write_community_report_svg, write_community_sizes_chart,
};

fn main() -> Result<()> {
    let csv_path = "data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let flow_report = detect_communities_lpa(
        &graph,
        LabelPropagationConfig {
            max_iterations: 30,
            weight_by: CommunityWeightBy::FlowCount,
            treat_undirected_for_propagation: true,
        },
    )?;

    let attack_report = detect_communities_lpa(
        &graph,
        LabelPropagationConfig {
            max_iterations: 30,
            weight_by: CommunityWeightBy::AttackCount,
            treat_undirected_for_propagation: true,
        },
    )?;

    println!("{}", render_community_report(&flow_report, 8));
    println!("\n{}", render_community_report(&attack_report, 8));

    write_community_report_file(&flow_report, "communities_by_flow.txt")?;
    write_community_report_file(&attack_report, "communities_by_attack.txt")?;

    write_community_report_svg(&flow_report, "communities_by_flow.svg")?;
    write_community_report_svg(&attack_report, "communities_by_attack.svg")?;
    write_community_sizes_chart(&attack_report, 10, "communities_by_attack_top10.png")?;
    write_community_dot_file(&graph, &attack_report, "communities_by_attack.dot")?;

    Ok(())
}