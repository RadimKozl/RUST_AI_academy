use gds_neo4j_analytics::{summarize_analytics, HostAnalyticsRow};

#[test]
fn summarize_analytics_ranks_pagerank_and_aggregates_communities() {
    let rows = vec![
        HostAnalyticsRow {
            name: "ISP_A".into(),
            pagerank: 0.25,
            louvain_community: 1,
            fastrp_emb: Some(vec![0.1, 0.2]),
            gcn_prob: Some(0.0077),
            sage_prob: Some(0.6858),
            label_attack: 0.0,
        },
        HostAnalyticsRow {
            name: "Ext_Attacker".into(),
            pagerank: 0.05,
            louvain_community: 2,
            fastrp_emb: None,
            gcn_prob: Some(0.8379),
            sage_prob: Some(0.9100),
            label_attack: 1.0,
        },
        HostAnalyticsRow {
            name: "Guest_1".into(),
            pagerank: 0.01,
            louvain_community: 1,
            fastrp_emb: None,
            gcn_prob: None,
            sage_prob: None,
            label_attack: 0.0,
        },
    ];

    let report = summarize_analytics("test_gds", Some("test"), true, &rows, 2);
    assert_eq!(report.total_hosts, 3);
    assert_eq!(report.community_count, 2);
    assert_eq!(report.top_pagerank[0].name, "ISP_A");
    assert_eq!(report.communities[0].community_id, 2);
    assert_eq!(report.communities[0].attack_count, 1);
}