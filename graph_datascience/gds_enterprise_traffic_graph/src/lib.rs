use csv::ReaderBuilder;
use petgraph::dot::{Config, Dot};
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use plotters::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::PI;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use thiserror::Error;

/// Domain errors for loading, filtering, and rendering network traffic graphs.
#[derive(Debug, Error)]
pub enum TrafficGraphError {
    #[error("failed to read CSV file '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write output file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("source or destination node is missing in graph index")]
    MissingNodeIndex,
    #[error("invalid subgraph budget: max_nodes must be >= 2 when max_edges > 0")]
    InvalidSubgraphBudget,
}

/// Raw CSV row matching the enterprise network traffic dataset schema.
#[derive(Debug, Deserialize, Clone)]
pub struct TrafficRow {
    #[serde(rename = "Timestamp")]
    pub timestamp: String,
    #[serde(rename = "Src_Node")]
    pub src_node: String,
    #[serde(rename = "Dst_Node")]
    pub dst_node: String,
    #[serde(rename = "Src_IP")]
    pub src_ip: String,
    #[serde(rename = "Dst_IP")]
    pub dst_ip: String,
    #[serde(rename = "Src_Port")]
    pub src_port: Option<u32>,
    #[serde(rename = "Dst_Port")]
    pub dst_port: Option<u32>,
    #[serde(rename = "Protocol")]
    pub protocol: String,
    #[serde(rename = "Fwd_Bytes")]
    pub fwd_bytes: Option<f64>,
    #[serde(rename = "Bwd_Bytes")]
    pub bwd_bytes: Option<f64>,
    #[serde(rename = "Label")]
    pub label: String,
}

/// Node metadata stored in the directed traffic graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkNode {
    pub name: String,
    pub is_destination_target: bool,
}

/// Aggregated edge payload between source and destination network nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct FlowEdge {
    pub flow_count: usize,
    pub attack_count: usize,
    pub total_bytes: f64,
    pub protocols: Vec<String>,
}

/// Summary statistics gathered during CSV ingestion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IngestionStats {
    pub total_rows: usize,
    pub attack_rows: usize,
    pub missing_fwd_bytes: usize,
    pub missing_bwd_bytes: usize,
}

/// Ranking criterion for selecting edges into a bounded subgraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeRankBy {
    FlowCount,
    AttackCount,
}

/// Constraints defining the extracted subgraph size and focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubgraphConfig {
    pub max_nodes: usize,
    pub max_edges: usize,
    pub only_attacks: bool,
    pub rank_by: EdgeRankBy,
}

#[derive(Debug, Clone, Copy)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct SvgLayoutConfig {
    pub width: f64,
    pub height: f64,
    pub radius_ratio: f64,
}

impl Default for SvgLayoutConfig {
    fn default() -> Self {
        Self {
            width: 1200.0,
            height: 800.0,
            radius_ratio: 0.35,
        }
    }
}

/// Loads rows from a CSV file while tolerating dirty/missing numeric fields.
pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, TrafficGraphError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| TrafficGraphError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for record in reader.deserialize::<TrafficRow>() {
        let row = record.map_err(|e| TrafficGraphError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;
        rows.push(row);
    }

    Ok(rows)
}

/// Aggregates raw traffic flows into a directed graph of network nodes.
pub fn build_traffic_graph(
    rows: &[TrafficRow],
) -> Result<(DiGraph<NetworkNode, FlowEdge>, IngestionStats), TrafficGraphError> {
    let mut stats = IngestionStats {
        total_rows: rows.len(),
        ..IngestionStats::default()
    };

    let mut dst_names: BTreeSet<String> = BTreeSet::new();
    let mut all_names: BTreeSet<String> = BTreeSet::new();

    for row in rows {
        let src = row.src_node.trim();
        let dst = row.dst_node.trim();
        if !src.is_empty() {
            all_names.insert(src.to_string());
        }
        if !dst.is_empty() {
            all_names.insert(dst.to_string());
            dst_names.insert(dst.to_string());
        }
        if row.label.trim() != "Normal" {
            stats.attack_rows += 1;
        }
        if row.fwd_bytes.is_none() {
            stats.missing_fwd_bytes += 1;
        }
        if row.bwd_bytes.is_none() {
            stats.missing_bwd_bytes += 1;
        }
    }

    let mut graph: DiGraph<NetworkNode, FlowEdge> = DiGraph::new();
    let mut node_map: HashMap<String, NodeIndex> = HashMap::with_capacity(all_names.len());

    for name in all_names {
        let is_dst = dst_names.contains(&name);
        let idx = graph.add_node(NetworkNode {
            name: name.clone(),
            is_destination_target: is_dst,
        });
        node_map.insert(name, idx);
    }

    struct EdgeAcc {
        flow_count: usize,
        attack_count: usize,
        total_bytes: f64,
        protocols: BTreeSet<String>,
    }

    let mut edge_acc: HashMap<(NodeIndex, NodeIndex), EdgeAcc> = HashMap::new();

    for row in rows {
        let src = row.src_node.trim();
        let dst = row.dst_node.trim();
        if src.is_empty() || dst.is_empty() {
            continue;
        }

        let src_idx = *node_map
            .get(src)
            .ok_or(TrafficGraphError::MissingNodeIndex)?;
        let dst_idx = *node_map
            .get(dst)
            .ok_or(TrafficGraphError::MissingNodeIndex)?;

        let bytes = row.fwd_bytes.unwrap_or(0.0) + row.bwd_bytes.unwrap_or(0.0);
        let is_attack = row.label.trim() != "Normal";
        let proto = row.protocol.trim().to_string();

        let entry = edge_acc.entry((src_idx, dst_idx)).or_insert_with(|| EdgeAcc {
            flow_count: 0,
            attack_count: 0,
            total_bytes: 0.0,
            protocols: BTreeSet::new(),
        });

        entry.flow_count += 1;
        if is_attack {
            entry.attack_count += 1;
        }
        entry.total_bytes += bytes;
        if !proto.is_empty() {
            entry.protocols.insert(proto);
        }
    }

    for ((src_idx, dst_idx), acc) in edge_acc {
        graph.add_edge(
            src_idx,
            dst_idx,
            FlowEdge {
                flow_count: acc.flow_count,
                attack_count: acc.attack_count,
                total_bytes: acc.total_bytes,
                protocols: acc.protocols.into_iter().collect(),
            },
        );
    }

    Ok((graph, stats))
}

/// Extracts a bounded subgraph respecting `max_nodes` and `max_edges`.
pub fn extract_subgraph(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    config: SubgraphConfig,
) -> Result<DiGraph<NetworkNode, FlowEdge>, TrafficGraphError> {
    if config.max_edges > 0 && config.max_nodes < 2 {
        return Err(TrafficGraphError::InvalidSubgraphBudget);
    }

    let mut candidates: Vec<(NodeIndex, NodeIndex, &FlowEdge)> = graph
        .edge_references()
        .filter(|e| !config.only_attacks || e.weight().attack_count > 0)
        .map(|e| (e.source(), e.target(), e.weight()))
        .collect();

    candidates.sort_by(|a, b| {
        let primary = match config.rank_by {
            EdgeRankBy::FlowCount => b.2.flow_count.cmp(&a.2.flow_count),
            EdgeRankBy::AttackCount => b
                .2
                .attack_count
                .cmp(&a.2.attack_count)
                .then_with(|| b.2.flow_count.cmp(&a.2.flow_count)),
        };
        primary
            .then_with(|| graph[a.0].name.cmp(&graph[b.0].name))
            .then_with(|| graph[a.1].name.cmp(&graph[b.1].name))
    });

    let mut sub: DiGraph<NetworkNode, FlowEdge> = DiGraph::new();
    let mut sub_nodes: HashMap<NodeIndex, NodeIndex> = HashMap::with_capacity(config.max_nodes);

    for (src_orig, dst_orig, weight) in candidates {
        if sub.edge_count() >= config.max_edges {
            break;
        }

        let new_nodes_needed = usize::from(!sub_nodes.contains_key(&src_orig))
            + usize::from(src_orig != dst_orig && !sub_nodes.contains_key(&dst_orig));

        if sub.node_count() + new_nodes_needed > config.max_nodes {
            continue;
        }

        let src_sub = *sub_nodes
            .entry(src_orig)
            .or_insert_with(|| sub.add_node(graph[src_orig].clone()));
        let dst_sub = *sub_nodes
            .entry(dst_orig)
            .or_insert_with(|| sub.add_node(graph[dst_orig].clone()));

        sub.add_edge(src_sub, dst_sub, weight.clone());
    }

    Ok(sub)
}

/// Renders a readable terminal summary of a graph or extracted subgraph.
pub fn render_graph_summary(
    title: &str,
    graph: &DiGraph<NetworkNode, FlowEdge>,
    stats: Option<&IngestionStats>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "=== {} ===", title);

    if let Some(s) = stats {
        let _ = writeln!(
            out,
            "CSV Rows: {} | Attacks: {} | Missing Fwd_Bytes: {} | Missing Bwd_Bytes: {}",
            s.total_rows, s.attack_rows, s.missing_fwd_bytes, s.missing_bwd_bytes
        );
    }

    let _ = writeln!(
        out,
        "Topology: {} nodes, {} directed edges\n",
        graph.node_count(),
        graph.edge_count()
    );

    let mut edges: Vec<(String, String, &FlowEdge)> = graph
        .edge_references()
        .map(|e| {
            (
                graph[e.source()].name.clone(),
                graph[e.target()].name.clone(),
                e.weight(),
            )
        })
        .collect();

    edges.sort_by(|a, b| {
        b.2.attack_count
            .cmp(&a.2.attack_count)
            .then_with(|| b.2.flow_count.cmp(&a.2.flow_count))
    });

    for (src, dst, w) in edges {
        let tag = if w.attack_count > 0 { "[!]" } else { "[ ]" };
        let _ = writeln!(
            out,
            "  {} {} -> {} | flows: {} | attacks: {} | bytes: {:.0} | proto: [{}]",
            tag,
            src,
            dst,
            w.flow_count,
            w.attack_count,
            w.total_bytes,
            w.protocols.join(", ")
        );
    }

    out
}

/// Exports the directed traffic graph to Graphviz DOT format.
pub fn render_traffic_dot(graph: &DiGraph<NetworkNode, FlowEdge>) -> String {
    let dot = Dot::with_attr_getters(
        graph,
        &[Config::EdgeNoLabel, Config::NodeNoLabel],
        &|_g, edge_ref| {
            let w = edge_ref.weight();
            let color = if w.attack_count > 0 { "red" } else { "gray40" };
            format!(
                r#"label="flows={} (atk={})\n{:.0} B" color="{}" penwidth={}"#,
                w.flow_count,
                w.attack_count,
                w.total_bytes,
                color,
                if w.attack_count > 0 { 2.0 } else { 1.0 }
            )
        },
        &|_g, (_idx, node)| {
            let shape = if node.is_destination_target {
                "box"
            } else {
                "ellipse"
            };
            format!(r#"label="{}" shape="{}"#, node.name, shape)
        },
    );
    format!("{:?}", dot)
}

/// Writes Graphviz DOT content to disk.
pub fn write_dot_file<P: AsRef<Path>>(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    path: P,
) -> Result<(), TrafficGraphError> {
    let path_ref = path.as_ref();
    let dot = render_traffic_dot(graph);
    fs::write(path_ref, dot).map_err(|e| TrafficGraphError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

/// Computes circular coordinates for nodes in a directed graph in pure Rust.
pub fn compute_circular_layout<N, E>(
    graph: &DiGraph<N, E>,
    cfg: SvgLayoutConfig,
) -> HashMap<NodeIndex, Point2D> {
    let count = graph.node_count();
    let mut positions = HashMap::with_capacity(count);
    if count == 0 {
        return positions;
    }

    let cx = cfg.width * 0.5;
    let cy = cfg.height * 0.5;
    let radius = cfg.width.min(cfg.height) * cfg.radius_ratio;

    for (idx_pos, node_idx) in graph.node_indices().enumerate() {
        let angle = if count == 1 {
            0.0
        } else {
            2.0 * PI * (idx_pos as f64) / (count as f64) - (PI * 0.5)
        };
        positions.insert(
            node_idx,
            Point2D {
                x: cx + radius * angle.cos(),
                y: cy + radius * angle.sin(),
            },
        );
    }

    positions
}

fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Renders a directed traffic subgraph to a standalone SVG file in pure Rust.
pub fn write_subgraph_svg<P: AsRef<Path>>(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: SvgLayoutConfig,
    output_svg: P,
) -> Result<(), TrafficGraphError> {
    let path_ref = output_svg.as_ref();
    let pos = compute_circular_layout(graph, cfg);
    let mut svg = String::new();

    let _ = writeln!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">"##,
        w = cfg.width,
        h = cfg.height
    );
    let _ = writeln!(
        svg,
        r##"  <defs><marker id="arrow-norm" viewBox="0 0 10 10" refX="22" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M 0 1 L 10 5 L 0 9 z" fill="#64748b"/></marker><marker id="arrow-atk" viewBox="0 0 10 10" refX="22" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse"><path d="M 0 1 L 10 5 L 0 9 z" fill="#dc2626"/></marker></defs>"##
    );
    let _ = writeln!(svg, r##"  <rect width="100%" height="100%" fill="#f8fafc"/>"##);

    for edge in graph.edge_references() {
        let (Some(p1), Some(p2)) = (pos.get(&edge.source()), pos.get(&edge.target())) else {
            continue;
        };
        let w = edge.weight();
        let is_atk = w.attack_count > 0;
        let color = if is_atk { "#dc2626" } else { "#64748b" };
        let marker = if is_atk {
            "url(#arrow-atk)"
        } else {
            "url(#arrow-norm)"
        };
        let stroke_w = (1.5_f64 + (w.flow_count.min(100) as f64) * 0.03).min(4.5_f64);

        let _ = writeln!(
            svg,
            r##"  <line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{color}" stroke-width="{stroke_w:.2}" marker-end="{marker}"/>"##,
            p1.x, p1.y, p2.x, p2.y
        );

        let mx = (p1.x + p2.x) * 0.5;
        let my = (p1.y + p2.y) * 0.5 - 6.0;
        let label = format!("{} flows ({} atk)", w.flow_count, w.attack_count);
        let _ = writeln!(
            svg,
            r##"  <text x="{mx:.1}" y="{my:.1}" text-anchor="middle" font-family="sans-serif" font-size="11" fill="{color}">{}</text>"##,
            escape_xml(&label)
        );
    }

    for node_idx in graph.node_indices() {
        let Some(p) = pos.get(&node_idx) else {
            continue;
        };
        let node = &graph[node_idx];
        let fill = if node.is_destination_target {
            "#dbeafe"
        } else {
            "#ffffff"
        };
        let stroke = if node.is_destination_target {
            "#1d4ed8"
        } else {
            "#334155"
        };

        let _ = writeln!(
            svg,
            r##"  <circle cx="{:.1}" cy="{:.1}" r="14" fill="{fill}" stroke="{stroke}" stroke-width="2"/>"##,
            p.x, p.y
        );
        let _ = writeln!(
            svg,
            r##"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-family="sans-serif" font-size="12" font-weight="600" fill="#0f172a">{}</text>"##,
            p.x,
            p.y + 26.0,
            escape_xml(&node.name)
        );
    }

    let _ = writeln!(svg, "</svg>");
    fs::write(path_ref, svg).map_err(|e| TrafficGraphError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

/// Renders a bar chart of `Attack` counts per destination node (`Dst_Node`) using `plotters`.
pub fn write_attacks_by_dst_chart<P: AsRef<Path>>(
    rows: &[TrafficRow],
    output_png: P,
) -> Result<(), TrafficGraphError> {
    let path_ref = output_png.as_ref();
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();

    for row in rows {
        if row.label.trim() != "Normal" {
            let dst = row.dst_node.trim();
            if !dst.is_empty() {
                *counts.entry(dst.to_string()).or_insert(0) += 1;
            }
        }
    }

    let max_val = counts.values().copied().max().unwrap_or(1);
    let items: Vec<(String, u32)> = counts.into_iter().collect();

    let root = BitMapBackend::new(path_ref, (960, 540)).into_drawing_area();
    root.fill(&WHITE)
        .map_err(|e| TrafficGraphError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(
            "Attack Flows by Destination Node",
            ("sans-serif", 22).into_font(),
        )
        .margin(20)
        .x_label_area_size(45)
        .y_label_area_size(55)
        .build_cartesian_2d(
            0usize..items.len().max(1),
            0u32..(max_val + (max_val / 5).max(1)),
        )
        .map_err(|e| TrafficGraphError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Attack count")
        .x_label_formatter(&|idx| {
            items
                .get(*idx)
                .map(|(name, _)| name.clone())
                .unwrap_or_default()
        })
        .draw()
        .map_err(|e| TrafficGraphError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, count))| {
            Rectangle::new([(i, 0), (i + 1, *count)], RED.mix(0.75).filled())
        }))
        .map_err(|e| TrafficGraphError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| TrafficGraphError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}