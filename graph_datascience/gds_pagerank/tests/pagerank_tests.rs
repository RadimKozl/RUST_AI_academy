use gds_pagerank::{
    PageRankConfig, PageRankError, PageRankWeightBy, TrafficRow, build_traffic_graph,
    compute_pagerank,
};

fn sample_rows() -> Vec<TrafficRow> {
    vec![
        TrafficRow {
            src_node: "WAF".into(),
            dst_node: "AD_Server".into(),
            fwd_bytes: Some(500.0),
            bwd_bytes: Some(500.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "AD_Server".into(),
            dst_node: "DB_Server".into(),
            fwd_bytes: Some(800.0),
            bwd_bytes: Some(400.0),
            label: "Normal".into(),
        },
        TrafficRow {
            src_node: "Ext_Attacker".into(),
            dst_node: "SIEM_Log".into(),
            fwd_bytes: Some(200.0),
            bwd_bytes: None,
            label: "Attack".into(),
        },
    ]
}

#[test]
fn pagerank_scores_sum_to_one_with_dangling_nodes() {
    let g = build_traffic_graph(&sample_rows());
    let report = compute_pagerank(&g, &PageRankConfig::default()).expect("pagerank");
    let total_mass: f64 = report.rankings.iter().map(|r| r.score).sum();

    assert!(report.converged);
    assert!((total_mass - 1.0).abs() < 1e-7);
    assert_eq!(report.rankings[0].node, "DB_Server");
}

#[test]
fn personalized_pagerank_concentrates_on_seed_and_targets() {
    let g = build_traffic_graph(&sample_rows());
    let cfg = PageRankConfig {
        damping: 0.85,
        max_iterations: 100,
        tolerance: 1e-9,
        weight_by: PageRankWeightBy::AttackCount,
        personalization_seeds: vec!["Ext_Attacker".into()],
    };

    let report = compute_pagerank(&g, &cfg).expect("ppr");
    let top_two: Vec<&str> = report
        .rankings
        .iter()
        .take(2)
        .map(|r| r.node.as_str())
        .collect();

    assert!(top_two.contains(&"Ext_Attacker"));
    assert!(top_two.contains(&"SIEM_Log"));
}

#[test]
fn rejects_unknown_seed_node() {
    let g = build_traffic_graph(&sample_rows());
    let cfg = PageRankConfig {
        personalization_seeds: vec!["NonExistent_Host".into()],
        ..PageRankConfig::default()
    };

    let err = compute_pagerank(&g, &cfg).unwrap_err();
    assert!(matches!(err, PageRankError::UnknownSeedNode(_)));
}