use anyhow::{Context, Result};
use gds_embeddings_node2vec::{
    Node2VecConfig, build_traffic_graph, compute_node2vec_embeddings, load_traffic_rows,
    render_embedding_report, write_embedding_report_file, write_embedding_similarity_chart,
};

fn main() -> Result<()> {
    let csv_path = "./data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let cfg = Node2VecConfig {
        dimension: 24,
        walks_per_node: 25,
        walk_length: 8,
        window_size: 3,
        p: 1.0,
        q: 0.5,
        seed: 42,
    };

    let report = compute_node2vec_embeddings(&graph, &cfg, "Ext_Attacker")?;
    println!("{}", render_embedding_report(&report, 12));

    write_embedding_report_file(&report, 25, "embeddings_attacker_neighbors.txt")?;
    write_embedding_similarity_chart(&report, 10, "embeddings_attacker_top10.png")?;

    Ok(())
}