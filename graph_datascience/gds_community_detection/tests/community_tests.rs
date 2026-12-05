use gds_community_detection::{
    CommunityError, CommunityWeightBy, LabelPropagationConfig, TrafficRow, build_traffic_graph,
    detect_communities_lpa,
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
            src_node: "VPN_ZTNA".into(),
            dst_node: "AD_Server".into(),
            fwd_bytes: Some(400.0),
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
        TrafficRow {
            src_node: "Ext_Attacker".into(),
            dst_node: "DB_Server".into(),
            fwd_bytes: Some(300.0),
            bwd_bytes: Some(100.0),
            label: "Attack".into(),
        },
    ]
}

#[test]
fn lpa_is_deterministic_across_repeated_runs() {
    let g = build_traffic_graph(&sample_rows());
    let cfg = LabelPropagationConfig {
        max_iterations: 15,
        weight_by: CommunityWeightBy::FlowCount,
        treat_undirected_for_propagation: true,
    };

    let r1 = detect_communities_lpa(&g, cfg).expect("r1");
    let r2 = detect_communities_lpa(&g, cfg).expect("r2");

    assert_eq!(r1, r2);
    assert_eq!(r1.node_to_community.len(), 6);
}

#[test]
fn rejects_zero_iterations() {
    let g = build_traffic_graph(&sample_rows());
    let err = detect_communities_lpa(
        &g,
        LabelPropagationConfig {
            max_iterations: 0,
            weight_by: CommunityWeightBy::AttackCount,
            treat_undirected_for_propagation: false,
        },
    )
    .unwrap_err();

    assert!(matches!(err, CommunityError::InvalidConfig));
}