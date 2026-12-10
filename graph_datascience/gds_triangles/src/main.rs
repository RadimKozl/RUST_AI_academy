use anyhow::{Context, Result};
use gds_triangles::{
    TriangleConfig, TriangleWeightBy, build_traffic_graph, compute_triangles, load_traffic_rows,
    render_triangle_report, write_triangle_chart, write_triangle_report_file,
};

fn main() -> Result<()> {
    let csv_path = "./data/enterprise_network_traffic_dirty_test.csv";
    let rows = load_traffic_rows(csv_path)
        .with_context(|| format!("failed to load '{csv_path}'"))?;
    let graph = build_traffic_graph(&rows);

    let topo_tri = compute_triangles(
        &graph,
        &TriangleConfig {
            weight_by: TriangleWeightBy::Topological,
            min_weight: 1.0,
        },
    );

    let attack_tri = compute_triangles(
        &graph,
        &TriangleConfig {
            weight_by: TriangleWeightBy::AttackCount,
            min_weight: 1.0,
        },
    );

    println!("{}", render_triangle_report(&topo_tri, 12));
    println!("\n{}", render_triangle_report(&attack_tri, 12));

    write_triangle_report_file(&topo_tri, 25, "triangles_topological.txt")?;
    write_triangle_report_file(&attack_tri, 25, "triangles_attacks.txt")?;
    write_triangle_chart(&topo_tri, 10, "triangles_topological_top10.png")?;
    write_triangle_chart(&attack_tri, 10, "triangles_attacks_top10.png")?;

    Ok(())
}