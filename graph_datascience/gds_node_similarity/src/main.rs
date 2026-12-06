use anyhow::{Context, Result};
use gds_node_similarity::{
    NeighborDirection, NodeSimilarityConfig, SimilarityMetric, SimilarityWeightBy,
    build_traffic_graph, compute_node_similarity, load_traffic_rows, render_similarity_report,
    write_similarity_chart, write_similarity_report_file,
};

fn main() -> Result<()> {
    let csv_path = "../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let jaccard_outgoing = compute_node_similarity(
        &graph,
        &NodeSimilarityConfig {
            metric: SimilarityMetric::Jaccard,
            direction: NeighborDirection::Outgoing,
            weight_by: SimilarityWeightBy::FlowCount,
            min_similarity: 0.25,
            top_k: 20,
            focus_nodes: Vec::new(),
        },
    )?;

    let cosine_incoming_attacks = compute_node_similarity(
        &graph,
        &NodeSimilarityConfig {
            metric: SimilarityMetric::Cosine,
            direction: NeighborDirection::Incoming,
            weight_by: SimilarityWeightBy::AttackCount,
            min_similarity: 0.5,
            top_k: 20,
            focus_nodes: Vec::new(),
        },
    )?;

    println!("{}", render_similarity_report(&jaccard_outgoing, 12));
    println!("\n{}", render_similarity_report(&cosine_incoming_attacks, 12));

    write_similarity_report_file(&jaccard_outgoing, 20, "similarity_jaccard_out.txt")?;
    write_similarity_report_file(&cosine_incoming_attacks, 20, "similarity_cosine_in_atk.txt")?;
    write_similarity_chart(&jaccard_outgoing, 10, "similarity_jaccard_out_top10.png")?;
    write_similarity_chart(
        &cosine_incoming_attacks,
        10,
        "similarity_cosine_in_atk_top10.png",
    )?;

    Ok(())
}
