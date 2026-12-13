use csv::ReaderBuilder;
use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use plotters::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TemporalError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("invalid window/bucket configuration: {0}")]
    InvalidConfig(String),
}

#[derive(Debug, Deserialize, Clone)]
pub struct TrafficRow {
    #[serde(rename = "Src_Node")]
    pub src_node: String,
    #[serde(rename = "Dst_Node")]
    pub dst_node: String,
    #[serde(rename = "Fwd_Bytes")]
    pub fwd_bytes: Option<f64>,
    #[serde(rename = "Bwd_Bytes")]
    pub bwd_bytes: Option<f64>,
    #[serde(rename = "Label")]
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkNode {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlowEdge {
    pub flow_count: usize,
    pub attack_count: usize,
    pub total_bytes: f64,
    pub last_event_idx: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TemporalConfig {
    /// Number of stream events kept in the sliding active window.
    pub sliding_window_events: usize,
    /// Number of events per discrete time bucket / snapshot.
    pub bucket_size: usize,
}

impl Default for TemporalConfig {
    fn default() -> Self {
        Self {
            sliding_window_events: 200,
            bucket_size: 250,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimeWindowSnapshot {
    pub bucket_id: usize,
    pub start_event: usize,
    pub end_event: usize,
    pub event_count: usize,
    pub active_nodes: usize,
    pub active_edges: usize,
    pub new_edges_in_bucket: usize,
    pub attack_events: usize,
    pub total_bytes: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StreamStepMetric {
    pub event_idx: usize,
    pub src: String,
    pub dst: String,
    pub is_attack: bool,
    pub window_active_nodes: usize,
    pub window_active_edges: usize,
    pub window_attack_ratio: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TemporalReport {
    pub total_events: usize,
    pub sliding_window_events: usize,
    pub bucket_size: usize,
    pub peak_attack_bucket: Option<usize>,
    pub snapshots: Vec<TimeWindowSnapshot>,
    pub stream_sample: Vec<StreamStepMetric>,
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, TemporalError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| TemporalError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| TemporalError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;
        rows.push(row);
    }
    Ok(rows)
}

pub fn build_temporal_graph(rows: &[TrafficRow]) -> DiGraph<NetworkNode, FlowEdge> {
    let mut names = BTreeSet::new();
    for r in rows {
        let s = r.src_node.trim();
        let d = r.dst_node.trim();
        if !s.is_empty() {
            names.insert(s.to_string());
        }
        if !d.is_empty() {
            names.insert(d.to_string());
        }
    }

    let mut graph = DiGraph::new();
    let mut idx_map = BTreeMap::new();
    for name in names {
        let idx = graph.add_node(NetworkNode { name: name.clone() });
        idx_map.insert(name, idx);
    }

    #[derive(Default)]
    struct Acc {
        flows: usize,
        attacks: usize,
        bytes: f64,
        last_idx: usize,
    }

    let mut edges: BTreeMap<(NodeIndex, NodeIndex), Acc> = BTreeMap::new();
    for (idx, r) in rows.iter().enumerate() {
        let s = r.src_node.trim();
        let d = r.dst_node.trim();
        if s.is_empty() || d.is_empty() {
            continue;
        }
        let u = idx_map[s];
        let v = idx_map[d];
        let entry = edges.entry((u, v)).or_default();
        entry.flows += 1;
        if r.label.trim() != "Normal" {
            entry.attacks += 1;
        }
        entry.bytes += r.fwd_bytes.unwrap_or(0.0) + r.bwd_bytes.unwrap_or(0.0);
        entry.last_idx = idx;
    }

    for ((u, v), acc) in edges {
        graph.add_edge(
            u,
            v,
            FlowEdge {
                flow_count: acc.flows,
                attack_count: acc.attacks,
                total_bytes: acc.bytes,
                last_event_idx: acc.last_idx,
            },
        );
    }

    graph
}

pub fn analyze_temporal_stream(
    rows: &[TrafficRow],
    cfg: &TemporalConfig,
) -> Result<TemporalReport, TemporalError> {
    if cfg.sliding_window_events == 0 || cfg.bucket_size == 0 {
        return Err(TemporalError::InvalidConfig(
            "sliding_window_events and bucket_size must be >= 1".to_string(),
        ));
    }

    let valid_rows: Vec<&TrafficRow> = rows
        .iter()
        .filter(|r| !r.src_node.trim().is_empty() && !r.dst_node.trim().is_empty())
        .collect();

    let total_events = valid_rows.len();
    let mut seen_edges: BTreeSet<(String, String)> = BTreeSet::new();

    // Sliding window state over recent events
    #[derive(Clone)]
    struct WinEvent {
        src: String,
        dst: String,
        is_attack: bool,
    }

    let mut window_queue: VecDeque<WinEvent> = VecDeque::new();
    let mut win_edge_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut win_node_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut win_attacks: usize = 0;

    let mut snapshots = Vec::new();
    let mut stream_sample = Vec::new();
    let sample_stride = (total_events / 25).max(1);

    let mut bucket_id = 0usize;
    let mut b_start = 0usize;
    let mut b_events = 0usize;
    let mut b_nodes: BTreeSet<String> = BTreeSet::new();
    let mut b_edges: BTreeSet<(String, String)> = BTreeSet::new();
    let mut b_new_edges = 0usize;
    let mut b_attacks = 0usize;
    let mut b_bytes = 0.0_f64;

    for (idx, r) in valid_rows.iter().enumerate() {
        let src = r.src_node.trim().to_string();
        let dst = r.dst_node.trim().to_string();
        let is_attack = r.label.trim() != "Normal";
        let bytes = r.fwd_bytes.unwrap_or(0.0) + r.bwd_bytes.unwrap_or(0.0);
        let edge_key = (src.clone(), dst.clone());

        if seen_edges.insert(edge_key.clone()) {
            b_new_edges += 1;
        }

        // Update sliding window
        window_queue.push_back(WinEvent {
            src: src.clone(),
            dst: dst.clone(),
            is_attack,
        });
        *win_edge_counts.entry(edge_key.clone()).or_insert(0) += 1;
        *win_node_counts.entry(src.clone()).or_insert(0) += 1;
        *win_node_counts.entry(dst.clone()).or_insert(0) += 1;
        if is_attack {
            win_attacks += 1;
        }

        while window_queue.len() > cfg.sliding_window_events {
            if let Some(ev) = window_queue.pop_front() {
                let ek = (ev.src.clone(), ev.dst.clone());
                if let Some(c) = win_edge_counts.get_mut(&ek) {
                    if *c <= 1 {
                        win_edge_counts.remove(&ek);
                    } else {
                        *c -= 1;
                    }
                }
                for n_name in [&ev.src, &ev.dst] {
                    if let Some(nc) = win_node_counts.get_mut(n_name) {
                        if *nc <= 1 {
                            win_node_counts.remove(n_name);
                        } else {
                            *nc -= 1;
                        }
                    }
                }
                if ev.is_attack && win_attacks > 0 {
                    win_attacks -= 1;
                }
            }
        }

        if idx % sample_stride == 0 || idx + 1 == total_events {
            let ratio = if window_queue.is_empty() {
                0.0
            } else {
                (win_attacks as f64) / (window_queue.len() as f64)
            };
            stream_sample.push(StreamStepMetric {
                event_idx: idx,
                src: src.clone(),
                dst: dst.clone(),
                is_attack,
                window_active_nodes: win_node_counts.len(),
                window_active_edges: win_edge_counts.len(),
                window_attack_ratio: ratio,
            });
        }

        // Update discrete time bucket
        b_events += 1;
        b_nodes.insert(src);
        b_nodes.insert(dst);
        b_edges.insert(edge_key);
        if is_attack {
            b_attacks += 1;
        }
        b_bytes += bytes;

        let bucket_full = b_events == cfg.bucket_size || idx + 1 == total_events;
        if bucket_full {
            snapshots.push(TimeWindowSnapshot {
                bucket_id,
                start_event: b_start,
                end_event: idx,
                event_count: b_events,
                active_nodes: b_nodes.len(),
                active_edges: b_edges.len(),
                new_edges_in_bucket: b_new_edges,
                attack_events: b_attacks,
                total_bytes: b_bytes,
            });
            bucket_id += 1;
            b_start = idx + 1;
            b_events = 0;
            b_nodes.clear();
            b_edges.clear();
            b_new_edges = 0;
            b_attacks = 0;
            b_bytes = 0.0;
        }
    }

    let peak_attack_bucket = snapshots
        .iter()
        .max_by(|a, b| {
            a.attack_events
                .cmp(&b.attack_events)
                .then_with(|| b.bucket_id.cmp(&a.bucket_id))
        })
        .filter(|s| s.attack_events > 0)
        .map(|s| s.bucket_id);

    Ok(TemporalReport {
        total_events,
        sliding_window_events: cfg.sliding_window_events,
        bucket_size: cfg.bucket_size,
        peak_attack_bucket,
        snapshots,
        stream_sample,
    })
}

pub fn active_edges_after_event(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    max_event_idx: usize,
) -> usize {
    graph
        .node_indices()
        .flat_map(|u| graph.edges_directed(u, Direction::Outgoing))
        .filter(|e| e.weight().last_event_idx <= max_event_idx)
        .count()
}

pub fn render_temporal_report(report: &TemporalReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Temporal & Streaming Graph | events: {} | sliding_win: {} | bucket: {} ===",
        report.total_events, report.sliding_window_events, report.bucket_size
    );
    match report.peak_attack_bucket {
        Some(b) => {
            let _ = writeln!(out, "Peak Attack Bucket: #{}", b);
        }
        None => {
            let _ = writeln!(out, "Peak Attack Bucket: none (0 attack events)");
        }
    }
    let _ = writeln!(
        out,
        "\n--- Time Bucket Snapshots ({}) ---",
        report.snapshots.len()
    );
    let _ = writeln!(
        out,
        "{:<7} {:<13} {:>7} {:>7} {:>7} {:>8} {:>8} {:>14}",
        "Bucket", "Events", "Count", "Nodes", "Edges", "NewEdges", "Attacks", "TotalBytes"
    );

    for s in &report.snapshots {
        let range = format!("{}..{}", s.start_event, s.end_event);
        let _ = writeln!(
            out,
            "{:<7} {:<13} {:>7} {:>7} {:>7} {:>8} {:>8} {:>14.0}",
            s.bucket_id,
            range,
            s.event_count,
            s.active_nodes,
            s.active_edges,
            s.new_edges_in_bucket,
            s.attack_events,
            s.total_bytes
        );
    }

    out
}

pub fn write_temporal_report_file<P: AsRef<Path>>(
    report: &TemporalReport,
    path: P,
) -> Result<(), TemporalError> {
    let path_ref = path.as_ref();
    let text = render_temporal_report(report);
    fs::write(path_ref, text).map_err(|e| TemporalError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_temporal_chart<P: AsRef<Path>>(
    report: &TemporalReport,
    output_png: P,
) -> Result<(), TemporalError> {
    let path_ref = output_png.as_ref();
    let buckets = &report.snapshots;
    let n_buckets = buckets.len().max(1);

    let max_edges = buckets
        .iter()
        .map(|s| s.active_edges.max(s.active_nodes))
        .max()
        .unwrap_or(1)
        .max(1) as f64;
    let y_max = max_edges * 1.15;
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Temporal Graph Snapshots (Active Edges per Bucket, size={})",
        report.bucket_size
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| TemporalError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(n_buckets as f64), y_min..y_max)
        .map_err(|e| TemporalError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Active edges")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{y:.0}")
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| TemporalError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = BLUE.mix(0.75).filled();

    chart
        .draw_series(buckets.iter().enumerate().map(|(i, s)| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, s.active_edges as f64)], bar_style)
        }))
        .map_err(|e| TemporalError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let label_style = TextStyle::from(("sans-serif", 13).into_font()).color(&BLACK);

    chart
        .draw_series(buckets.iter().enumerate().map(|(i, s)| {
            let center_x = i as f64 + 0.25;
            let label_y = y_min * 0.55;
            Text::new(format!("B{}", s.bucket_id), (center_x, label_y), label_style.clone())
        }))
        .map_err(|e| TemporalError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| TemporalError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}