use neo4rs::{query, ConfigBuilder, Graph};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

pub const DEFAULT_GDS_GRAPH: &str = "enterprise_traffic_gds";

#[derive(Debug, Error)]
pub enum GdsAnalyticsError {
    #[error("neo4j error: {0}")]
    Neo4j(#[from] neo4rs::Error),
    #[error("neo4j deserialization error: {0}")]
    Neo4jDe(#[from] neo4rs::DeError),
    #[error("invalid neo4j configuration: {0}")]
    Neo4jConfig(String),
    #[error("invalid analytics parameter: {0}")]
    InvalidConfig(String),
}

#[derive(Debug, Clone)]
pub struct GdsEnvConfig {
    pub uri: String,
    pub username: String,
    pub password: String,
    pub database: String,
    pub graph_name: String,
    pub fastrp_dim: usize,
    pub run_fastrp: bool,
    pub top_k: usize,
}

impl GdsEnvConfig {
    pub fn from_env() -> Self {
        for candidate in [".env", "../.env", "../../.env", "../../../.env"] {
            if Path::new(candidate).exists() {
                let _ = dotenvy::from_path(candidate);
                break;
            }
        }
        let _ = dotenvy::dotenv();

        let graph_name = std::env::var("GDS_GRAPH_NAME")
            .unwrap_or_else(|_| DEFAULT_GDS_GRAPH.to_string());

        let fastrp_dim = std::env::var("GDS_FASTRP_DIM")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(16);

        let run_fastrp = std::env::var("GDS_RUN_FASTRP")
            .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(true);

        let top_k = std::env::var("GDS_TOP_K")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(10);

        Self {
            uri: std::env::var("NEO4J_URI")
                .unwrap_or_else(|_| "bolt://localhost:7687".to_string()),
            username: std::env::var("NEO4J_USERNAME")
                .unwrap_or_else(|_| "neo4j".to_string()),
            password: std::env::var("NEO4J_PASSWORD")
                .unwrap_or_else(|_| "password".to_string()),
            database: std::env::var("NEO4J_DATABASE")
                .unwrap_or_else(|_| "neo4j".to_string()),
            graph_name,
            fastrp_dim,
            run_fastrp,
            top_k,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GdsProjectionStats {
    pub graph_name: String,
    pub node_count: i64,
    pub relationship_count: i64,
    pub project_millis: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostAnalyticsRow {
    pub name: String,
    pub pagerank: f64,
    pub louvain_community: i64,
    pub fastrp_emb: Option<Vec<f64>>,
    pub gcn_prob: Option<f64>,
    pub sage_prob: Option<f64>,
    pub label_attack: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommunityStats {
    pub community_id: i64,
    pub host_count: usize,
    pub attack_count: usize,
    pub avg_pagerank: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsReport {
    pub graph_name: String,
    pub split_filter: Option<String>,
    pub fastrp_executed: bool,
    pub total_hosts: usize,
    pub community_count: usize,
    pub top_pagerank: Vec<HostAnalyticsRow>,
    pub communities: Vec<CommunityStats>,
    pub rows: Vec<HostAnalyticsRow>,
}

pub async fn connect_neo4j(cfg: &GdsEnvConfig) -> Result<Graph, GdsAnalyticsError> {
    let neo_cfg = ConfigBuilder::new()
        .uri(cfg.uri.as_str())
        .user(cfg.username.as_str())
        .password(cfg.password.as_str())
        .db(cfg.database.as_str())
        .build()
        .map_err(|e| GdsAnalyticsError::Neo4jConfig(e.to_string()))?;

    Graph::connect(neo_cfg).await.map_err(GdsAnalyticsError::from)
}

pub async fn check_gds_available(neo: &Graph) -> Result<String, GdsAnalyticsError> {
    let mut rows = neo.execute(query("RETURN gds.version() AS version")).await?;
    if let Some(row) = rows.next().await? {
        let version: String = row.get("version")?;
        return Ok(version);
    }
    Err(GdsAnalyticsError::InvalidConfig(
        "gds.version() returned no rows".to_string(),
    ))
}

/// Safely discards the existing GDS projection, if it exists.
pub async fn drop_gds_graph_if_exists(
    neo: &Graph,
    graph_name: &str,
) -> Result<(), GdsAnalyticsError> {
    let cypher = "CALL gds.graph.exists($name) YIELD exists
                  WITH exists WHERE exists
                  CALL gds.graph.drop($name, false) YIELD graphName
                  RETURN graphName";
    let mut rows = neo.execute(query(cypher).param("name", graph_name)).await?;
    while rows.next().await?.is_some() {}
    Ok(())
}

/// Creates a projection :Host -> :FLOW in Neo4j GDS.
pub async fn project_traffic_graph(
    neo: &Graph,
    graph_name: &str,
    split_filter: Option<&str>,
) -> Result<GdsProjectionStats, GdsAnalyticsError> {
    drop_gds_graph_if_exists(neo, graph_name).await?;

    let (cypher, needs_split) = match split_filter {
        Some("train") | Some("test") => (
            "MATCH (s:Host)-[r:FLOW {split: $split}]->(d:Host)
             WITH gds.graph.project(
                 $graph_name,
                 s,
                 d,
                 {
                     sourceNodeLabels: labels(s),
                     targetNodeLabels: labels(d),
                     relationshipType: type(r)
                 },
                 { undirectedRelationshipTypes: ['FLOW'] }
             ) AS g
             RETURN g.graphName AS graph_name,
                    g.nodeCount AS node_count,
                    g.relationshipCount AS relationship_count,
                    g.projectMillis AS project_millis",
            true,
        ),
        _ => (
            "CALL gds.graph.project(
                 $graph_name,
                 'Host',
                 {
                     FLOW: {
                         type: 'FLOW',
                         orientation: 'UNDIRECTED'
                     }
                 }
             )
             YIELD graphName AS graph_name,
                   nodeCount AS node_count,
                   relationshipCount AS relationship_count,
                   projectMillis AS project_millis
             RETURN graph_name, node_count, relationship_count, project_millis",
            false,
        ),
    };

    let mut q = query(cypher).param("graph_name", graph_name);
    if needs_split {
        if let Some(s) = split_filter {
            q = q.param("split", s);
        }
    }

    let mut rows = neo.execute(q).await?;
    let row = rows.next().await?.ok_or_else(|| {
        GdsAnalyticsError::InvalidConfig("gds.graph.project returned no statistics".to_string())
    })?;

    Ok(GdsProjectionStats {
        graph_name: row.get("graph_name")?,
        node_count: row.get("node_count")?,
        relationship_count: row.get("relationship_count")?,
        project_millis: row.get("project_millis")?,
    })
}

/// Runs PageRank (writes back to `h.gds_pagerank`).
pub async fn run_pagerank_write(neo: &Graph, graph_name: &str) -> Result<i64, GdsAnalyticsError> {
    let mut rows = neo
        .execute(
            query(
                "CALL gds.pageRank.write($graph_name, {
                     writeProperty: 'gds_pagerank',
                     maxIterations: 20,
                     dampingFactor: 0.85
                 })
                 YIELD nodePropertiesWritten
                 RETURN nodePropertiesWritten",
            )
            .param("graph_name", graph_name),
        )
        .await?;

    let written = if let Some(row) = rows.next().await? {
        row.get::<i64>("nodePropertiesWritten")?
    } else {
        0
    };
    Ok(written)
}

/// Runs Louvain community detection (writes back to `h.gds_louvain`).
pub async fn run_louvain_write(neo: &Graph, graph_name: &str) -> Result<i64, GdsAnalyticsError> {
    let mut rows = neo
        .execute(
            query(
                "CALL gds.louvain.write($graph_name, {
                     writeProperty: 'gds_louvain'
                 })
                 YIELD nodePropertiesWritten
                 RETURN nodePropertiesWritten",
            )
            .param("graph_name", graph_name),
        )
        .await?;

    let written = if let Some(row) = rows.next().await? {
        row.get::<i64>("nodePropertiesWritten")?
    } else {
        0
    };
    Ok(written)
}

/// Runs FastRP (writes back to `h.gds_fastrp`). Returns `Ok(true)` or `Err` if the procedure is missing.
pub async fn run_fastrp_write(
    neo: &Graph,
    graph_name: &str,
    embedding_dimension: usize,
) -> Result<i64, GdsAnalyticsError> {
    let mut rows = neo
        .execute(
            query(
                "CALL gds.fastRP.write($graph_name, {
                     writeProperty: 'gds_fastrp',
                     embeddingDimension: $dim,
                     iterationWeights: [0.0, 1.0, 0.7, 0.4]
                 })
                 YIELD nodePropertiesWritten
                 RETURN nodePropertiesWritten",
            )
            .param("graph_name", graph_name)
            .param("dim", embedding_dimension as i64),
        )
        .await?;

    let written = if let Some(row) = rows.next().await? {
        row.get::<i64>("nodePropertiesWritten")?
    } else {
        0
    };
    Ok(written)
}

/// Loads analytical metrics from Neo4j back into typed structures in Rust.
pub async fn fetch_host_analytics(
    neo: &Graph,
    split_filter: Option<&str>,
) -> Result<Vec<HostAnalyticsRow>, GdsAnalyticsError> {
    let cypher = match split_filter {
        Some("test") => {
            "MATCH (h:Host)
             WHERE coalesce(h.in_test, true) = true
             RETURN h.name AS name,
                    coalesce(h.gds_pagerank, 0.0) AS pagerank,
                    coalesce(h.gds_louvain, -1) AS louvain_community,
                    h.gds_fastrp AS fastrp_emb,
                    h.gcn_prob AS gcn_prob,
                    h.sage_prob AS sage_prob,
                    coalesce(h.test_label_attack, h.label_attack, 0.0) AS label_attack
             ORDER BY pagerank DESC, name ASC"
        }
        Some("train") => {
            "MATCH (h:Host)
             WHERE coalesce(h.in_train, true) = true
             RETURN h.name AS name,
                    coalesce(h.gds_pagerank, 0.0) AS pagerank,
                    coalesce(h.gds_louvain, -1) AS louvain_community,
                    h.gds_fastrp AS fastrp_emb,
                    h.gcn_prob AS gcn_prob,
                    h.sage_prob AS sage_prob,
                    coalesce(h.train_label_attack, h.label_attack, 0.0) AS label_attack
             ORDER BY pagerank DESC, name ASC"
        }
        _ => {
            "MATCH (h:Host)
             RETURN h.name AS name,
                    coalesce(h.gds_pagerank, 0.0) AS pagerank,
                    coalesce(h.gds_louvain, -1) AS louvain_community,
                    h.gds_fastrp AS fastrp_emb,
                    h.gcn_prob AS gcn_prob,
                    h.sage_prob AS sage_prob,
                    coalesce(h.label_attack, 0.0) AS label_attack
             ORDER BY pagerank DESC, name ASC"
        }
    };

    let mut rows_stream = neo.execute(query(cypher)).await?;
    let mut out = Vec::new();
    while let Some(row) = rows_stream.next().await? {
        let fastrp_emb: Option<Vec<f64>> = row.get("fastrp_emb").ok();
        let gcn_prob: Option<f64> = row.get("gcn_prob").ok();
        let sage_prob: Option<f64> = row.get("sage_prob").ok();

        out.push(HostAnalyticsRow {
            name: row.get("name")?,
            pagerank: row.get("pagerank")?,
            louvain_community: row.get("louvain_community")?,
            fastrp_emb,
            gcn_prob,
            sage_prob,
            label_attack: row.get("label_attack")?,
        });
    }
    Ok(out)
}

pub fn summarize_analytics(
    graph_name: &str,
    split_filter: Option<&str>,
    fastrp_executed: bool,
    rows: &[HostAnalyticsRow],
    top_k: usize,
) -> AnalyticsReport {
    #[derive(Default)]
    struct CommAcc {
        host_count: usize,
        attack_count: usize,
        pagerank_sum: f64,
    }

    let mut comm_map: BTreeMap<i64, CommAcc> = BTreeMap::new();
    for r in rows {
        let acc = comm_map.entry(r.louvain_community).or_default();
        acc.host_count += 1;
        if r.label_attack >= 0.5 {
            acc.attack_count += 1;
        }
        acc.pagerank_sum += r.pagerank;
    }

    let mut communities: Vec<CommunityStats> = comm_map
        .into_iter()
        .map(|(community_id, acc)| CommunityStats {
            community_id,
            host_count: acc.host_count,
            attack_count: acc.attack_count,
            avg_pagerank: if acc.host_count > 0 {
                acc.pagerank_sum / acc.host_count as f64
            } else {
                0.0
            },
        })
        .collect();

    communities.sort_by(|a, b| {
        b.attack_count
            .cmp(&a.attack_count)
            .then_with(|| b.host_count.cmp(&a.host_count))
    });

    let mut sorted_rows = rows.to_vec();
    sorted_rows.sort_by(|a, b| {
        b.pagerank
            .total_cmp(&a.pagerank)
            .then_with(|| a.name.cmp(&b.name))
    });

    let top_pagerank = sorted_rows.iter().take(top_k).cloned().collect();
    let community_count = communities.len();

    AnalyticsReport {
        graph_name: graph_name.to_string(),
        split_filter: split_filter.map(ToString::to_string),
        fastrp_executed,
        total_hosts: rows.len(),
        community_count,
        top_pagerank,
        communities,
        rows: sorted_rows,
    }
}