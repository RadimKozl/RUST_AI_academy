use gds_triangles::{
    TrafficRow, TriangleConfig, TriangleWeightBy, build_traffic_graph, compute_triangles,
};

fn k4_rows() -> Vec<TrafficRow> {
    let nodes = ["N1", "N2", "N3", "N4"];
    let mut rows = Vec::new();
    for i in 0..nodes.len() {
        for j in (i + 1)..nodes.len() {
            rows.push(TrafficRow {
                src_node: nodes[i].into(),
                dst_node: nodes[j].into(),
                fwd_bytes: Some(100.0),
                bwd_bytes: Some(100.0),
                label: "Normal".into(),
            });
        }
    }
    rows
}

#[test]
fn computes_exact_triangles_and_unit_clustering_on_k4() {
    let g = build_traffic_graph(&k4_rows());
    let rep = compute_triangles(&g, &TriangleConfig::default());

    assert_eq!(rep.total_triangles, 4);
    assert!((rep.global_transitivity - 1.0).abs() < 1e-9);
    assert!((rep.average_clustering - 1.0).abs() < 1e-9);
    for r in &rep.rankings {
        assert_eq!(r.triangles, 3);
        assert!((r.clustering_coeff - 1.0).abs() < 1e-9);
    }
}

#[test]
fn filters_to_attack_subgraph_triangles() {
    let mut rows = k4_rows();
    // Mark only N1-N2, N2-N3, N1-N3 as Attack -> 1 attack triangle
    for r in rows.iter_mut() {
        if r.src_node != "N4" && r.dst_node != "N4" {
            r.label = "Attack".into();
        }
    }
    let g = build_traffic_graph(&rows);
    let rep = compute_triangles(
        &g,
        &TriangleConfig {
            weight_by: TriangleWeightBy::AttackCount,
            min_weight: 1.0,
        },
    );

    assert_eq!(rep.total_triangles, 1);
}