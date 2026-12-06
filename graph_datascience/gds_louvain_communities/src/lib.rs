use csv::ReaderBuilder;
use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use plotters::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LouvainError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("invalid louvain config: {0}")]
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LouvainWeightBy {
    FlowCount,
    TotalBytes,
    AttackCount,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LouvainConfig {
    pub weight_by: LouvainWeightBy,
    /// Resolution parameter gamma (> 0.0; standard modularity is 1.0).
    pub resolution: f64,
    /// Maximum outer aggregation passes across hierarchical levels.
    pub max_passes: usize,
    /// Maximum local-moving sweeps per level.
    pub max_local_sweeps: usize,
    /// Minimum modularity gain required to continue refining/aggregating.
    pub min_gain: f64,
}

impl Default for LouvainConfig {
    fn default() -> Self {
        Self {
            weight_by: LouvainWeightBy::FlowCount,
            resolution: 1.0,
            max_passes: 10,
            max_local_sweeps: 50,
            min_gain: 1e-7,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CommunitySummary {
    pub rank: usize,
    pub community_id: usize,
    pub size: usize,
    pub internal_weight: f64,
    pub attack_flows: usize,
    pub total_flows: usize,
    pub sample_members: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LouvainReport {
    pub weight_by: LouvainWeightBy,
    pub resolution: f64,
    pub levels_executed: usize,
    pub modularity: f64,
    pub node_count: usize,
    pub community_count: usize,
    pub communities: Vec<CommunitySummary>,
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, LouvainError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| LouvainError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| LouvainError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;
        rows.push(row);
    }
    Ok(rows)
}

pub fn build_traffic_graph(rows: &[TrafficRow]) -> DiGraph<NetworkNode, FlowEdge> {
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
    }

    let mut edges: BTreeMap<(NodeIndex, NodeIndex), Acc> = BTreeMap::new();
    for r in rows {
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
    }

    for ((u, v), acc) in edges {
        graph.add_edge(
            u,
            v,
            FlowEdge {
                flow_count: acc.flows,
                attack_count: acc.attacks,
                total_bytes: acc.bytes,
            },
        );
    }

    graph
}

fn edge_weight(w: &FlowEdge, by: LouvainWeightBy) -> f64 {
    match by {
        LouvainWeightBy::FlowCount => w.flow_count as f64,
        LouvainWeightBy::TotalBytes => w.total_bytes.max(0.0),
        LouvainWeightBy::AttackCount => w.attack_count as f64,
    }
}

/// Builds symmetric adjacency weights for modularity calculation:
/// for undirected pair {u, v} (u < v), weight is w(u -> v) + w(v -> u).
/// Self-loops are kept on diagonal.
fn build_symmetric_matrix(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    by: LouvainWeightBy,
) -> (Vec<BTreeMap<usize, f64>>, Vec<f64>, f64) {
    let n = graph.node_count();
    let mut adj: Vec<BTreeMap<usize, f64>> = vec![BTreeMap::new(); n];
    let mut degrees = vec![0.0_f64; n];
    let mut total_edge_weight = 0.0_f64;

    for u in graph.node_indices() {
        let ui = u.index();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            let w = edge_weight(e.weight(), by);
            if w <= 0.0 {
                continue;
            }
            let vi = e.target().index();
            if ui == vi {
                *adj[ui].entry(ui).or_insert(0.0) += w;
                degrees[ui] += w;
                total_edge_weight += w;
            } else {
                *adj[ui].entry(vi).or_insert(0.0) += w;
                *adj[vi].entry(ui).or_insert(0.0) += w;
                degrees[ui] += w;
                degrees[vi] += w;
                total_edge_weight += w;
            }
        }
    }

    (adj, degrees, total_edge_weight)
}

fn compute_modularity(
    comm: &[usize],
    adj: &[BTreeMap<usize, f64>],
    degrees: &[f64],
    m: f64,
    resolution: f64,
) -> f64 {
    if m <= 0.0 {
        return 0.0;
    }
    let two_m = 2.0 * m;
    let mut comm_tot = BTreeMap::<usize, f64>::new();
    for (i, &c) in comm.iter().enumerate() {
        *comm_tot.entry(c).or_insert(0.0) += degrees[i];
    }

    let mut comm_in = BTreeMap::<usize, f64>::new();
    for (u, neighbors) in adj.iter().enumerate() {
        let cu = comm[u];
        for (&v, &w) in neighbors {
            if comm[v] == cu {
                if u == v {
                    *comm_in.entry(cu).or_insert(0.0) += w;
                } else if u < v {
                    *comm_in.entry(cu).or_insert(0.0) += 2.0 * w;
                }
            }
        }
    }

    let mut q = 0.0;
    let all_comms: BTreeSet<usize> = comm_tot.keys().copied().collect();
    for c in all_comms {
        let sum_in = comm_in.get(&c).copied().unwrap_or(0.0);
        let sum_tot = comm_tot.get(&c).copied().unwrap_or(0.0);
        q += (sum_in / two_m) - resolution * (sum_tot / two_m).powi(2);
    }
    q
}

fn compact_partition(partition: &mut [usize], degrees: &[f64]) -> Vec<f64> {
    let mut unique_c: Vec<usize> = partition
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    unique_c.sort_unstable();

    let mut c_map = BTreeMap::new();
    for (idx, &old) in unique_c.iter().enumerate() {
        c_map.insert(old, idx);
    }
    for p in partition.iter_mut() {
        *p = c_map[p];
    }

    let mut tot_weight = vec![0.0_f64; unique_c.len()];
    for (idx, &c) in partition.iter().enumerate() {
        tot_weight[c] += degrees[idx];
    }
    tot_weight
}

fn aggregate_graph(
    adj: &[BTreeMap<usize, f64>],
    comm: &[usize],
) -> (Vec<BTreeMap<usize, f64>>, Vec<f64>) {
    let mut unique_comms: Vec<usize> = comm
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    unique_comms.sort_unstable();

    let mut comm_to_new: BTreeMap<usize, usize> = BTreeMap::new();
    for (new_id, &old_c) in unique_comms.iter().enumerate() {
        comm_to_new.insert(old_c, new_id);
    }

    let mapped_comm: Vec<usize> = comm.iter().map(|&old_c| comm_to_new[&old_c]).collect();
    let k_new = unique_comms.len();
    let mut new_adj: Vec<BTreeMap<usize, f64>> = vec![BTreeMap::new(); k_new];

    for (u, neighbors) in adj.iter().enumerate() {
        let cu = mapped_comm[u];
        for (&v, &w) in neighbors {
            let cv = mapped_comm[v];
            if u == v {
                *new_adj[cu].entry(cu).or_insert(0.0) += w;
            } else if u < v {
                if cu == cv {
                    *new_adj[cu].entry(cu).or_insert(0.0) += 2.0 * w;
                } else {
                    *new_adj[cu].entry(cv).or_insert(0.0) += w;
                    *new_adj[cv].entry(cu).or_insert(0.0) += w;
                }
            }
        }
    }

    let mut new_degrees = vec![0.0_f64; k_new];
    for i in 0..k_new {
        let mut deg_sum = 0.0;
        for (&j, &w) in &new_adj[i] {
            if i == j {
                deg_sum += w;
            } else {
                deg_sum += w;
            }
        }
        new_degrees[i] = deg_sum;
    }

    (new_adj, new_degrees)
}

pub fn compute_louvain(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: &LouvainConfig,
) -> Result<LouvainReport, LouvainError> {
    if cfg.resolution <= 0.0 {
        return Err(LouvainError::InvalidConfig(
            "resolution must be greater than 0.0".into(),
        ));
    }
    if cfg.max_passes == 0 || cfg.max_local_sweeps == 0 {
        return Err(LouvainError::InvalidConfig(
            "max_passes and max_local_sweeps must be at least 1".into(),
        ));
    }

    let n = graph.node_count();
    if n == 0 {
        return Ok(LouvainReport {
            weight_by: cfg.weight_by,
            resolution: cfg.resolution,
            levels_executed: 0,
            modularity: 0.0,
            node_count: 0,
            community_count: 0,
            communities: Vec::new(),
        });
    }

    let (mut adj, mut degrees, m) = build_symmetric_matrix(graph, cfg.weight_by);
    let two_m = 2.0 * m;

    let mut base_to_super: Vec<usize> = (0..n).collect();
    let mut levels_executed = 0usize;

    if m > 0.0 {
        for _pass in 0..cfg.max_passes {
            let cur_n = adj.len();
            let mut partition: Vec<usize> = (0..cur_n).collect();
            let mut tot_weight = compact_partition(&mut partition, &degrees);
            let mut moved_any_in_pass = false;

            for _sweep in 0..cfg.max_local_sweeps {
                let mut moved_in_sweep = false;

                for i in 0..cur_n {
                    let ki = degrees[i];
                    if ki <= 0.0 {
                        continue;
                    }

                    let old_c = partition[i];
                    let mut comm_weights: BTreeMap<usize, f64> = BTreeMap::new();
                    for (&nb, &w) in &adj[i] {
                        if nb != i {
                            *comm_weights.entry(partition[nb]).or_insert(0.0) += w;
                        }
                    }

                    let w_to_old = comm_weights.get(&old_c).copied().unwrap_or(0.0);
                    tot_weight[old_c] = (tot_weight[old_c] - ki).max(0.0);

                    let mut best_c = old_c;
                    let mut best_delta = 0.0_f64;

                    let mut candidates: BTreeSet<usize> = comm_weights.keys().copied().collect();
                    candidates.insert(old_c);

                    for c in candidates {
                        let w_ic = if c == old_c {
                            w_to_old
                        } else {
                            comm_weights.get(&c).copied().unwrap_or(0.0)
                        };
                        let tot_c = tot_weight.get(c).copied().unwrap_or(0.0);

                        let gain_insert = w_ic - cfg.resolution * (tot_c * ki) / two_m;
                        let gain_old = w_to_old - cfg.resolution * (tot_weight[old_c] * ki) / two_m;
                        let delta = gain_insert - gain_old;

                        if delta > best_delta + cfg.min_gain
                            || ((delta - best_delta).abs() <= cfg.min_gain && c < best_c)
                        {
                            best_delta = delta;
                            best_c = c;
                        }
                    }

                    partition[i] = best_c;
                    if best_c < tot_weight.len() {
                        tot_weight[best_c] += ki;
                    }

                    if best_c != old_c {
                        moved_in_sweep = true;
                        moved_any_in_pass = true;
                    }
                }

                tot_weight = compact_partition(&mut partition, &degrees);

                if !moved_in_sweep {
                    break;
                }
            }

            levels_executed += 1;

            for b in &mut base_to_super {
                *b = partition[*b];
            }

            if !moved_any_in_pass {
                break;
            }

            let (next_adj, next_deg) = aggregate_graph(&adj, &partition);
            if next_adj.len() == cur_n {
                break;
            }
            adj = next_adj;
            degrees = next_deg;
        }
    }

    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (node_idx, &cid) in base_to_super.iter().enumerate() {
        groups.entry(cid).or_default().push(node_idx);
    }

    let mut ordered_groups: Vec<(usize, Vec<usize>)> = groups.into_iter().collect();
    ordered_groups.sort_by(|a, b| {
        b.1.len()
            .cmp(&a.1.len())
            .then_with(|| graph[NodeIndex::new(a.1[0])].name.cmp(&graph[NodeIndex::new(b.1[0])].name))
    });

    let mut final_comm_of_node = vec![0usize; n];
    for (new_id, (_old_id, members)) in ordered_groups.iter().enumerate() {
        for &u in members {
            final_comm_of_node[u] = new_id;
        }
    }

    let (base_adj, base_deg, base_m) = build_symmetric_matrix(graph, cfg.weight_by);
    let modularity =
        compute_modularity(&final_comm_of_node, &base_adj, &base_deg, base_m, cfg.resolution);

    let mut summaries = Vec::with_capacity(ordered_groups.len());
    for (rank_idx, (_comm_id, members)) in ordered_groups.iter().enumerate() {
        let member_set: BTreeSet<usize> = members.iter().copied().collect();
        let mut internal_weight = 0.0;
        let mut attack_flows = 0usize;
        let mut total_flows = 0usize;

        for &u in members {
            let u_idx = NodeIndex::new(u);
            for e in graph.edges_directed(u_idx, Direction::Outgoing) {
                let v = e.target().index();
                if member_set.contains(&v) {
                    internal_weight += edge_weight(e.weight(), cfg.weight_by);
                    attack_flows += e.weight().attack_count;
                    total_flows += e.weight().flow_count;
                }
            }
        }

        let mut sample_members: Vec<String> = members
            .iter()
            .map(|&u| graph[NodeIndex::new(u)].name.clone())
            .collect();
        sample_members.sort();
        sample_members.truncate(5);

        summaries.push(CommunitySummary {
            rank: rank_idx + 1,
            community_id: rank_idx,
            size: members.len(),
            internal_weight,
            attack_flows,
            total_flows,
            sample_members,
        });
    }

    let community_count = summaries.len();

    Ok(LouvainReport {
        weight_by: cfg.weight_by,
        resolution: cfg.resolution,
        levels_executed,
        modularity,
        node_count: n,
        community_count,
        communities: summaries,
    })
}

pub fn render_louvain_report(report: &LouvainReport, top_n: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Louvain Communities | weight: {:?} | gamma: {:.2} | levels: {} | Q: {:.6} ===",
        report.weight_by, report.resolution, report.levels_executed, report.modularity
    );
    let _ = writeln!(
        out,
        "Nodes: {} | Communities: {} | Showing Top: {}",
        report.node_count,
        report.community_count,
        top_n.min(report.communities.len())
    );
    let _ = writeln!(
        out,
        "{:<5} {:<8} {:>8} {:>12} {:>10} {:>10}  {:<36}",
        "Rank", "CommID", "Size", "IntWeight", "AtkFlows", "TotFlows", "Sample Members"
    );

    for c in report.communities.iter().take(top_n) {
        let preview = c.sample_members.join(", ");
        let _ = writeln!(
            out,
            "{:<5} {:<8} {:>8} {:>12.1} {:>10} {:>10}  {:<36}",
            c.rank, c.community_id, c.size, c.internal_weight, c.attack_flows, c.total_flows, preview
        );
    }

    out
}

pub fn write_louvain_report_file<P: AsRef<Path>>(
    report: &LouvainReport,
    top_n: usize,
    path: P,
) -> Result<(), LouvainError> {
    let path_ref = path.as_ref();
    let text = render_louvain_report(report, top_n);
    fs::write(path_ref, text).map_err(|e| LouvainError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_louvain_chart<P: AsRef<Path>>(
    report: &LouvainReport,
    top_n: usize,
    output_png: P,
) -> Result<(), LouvainError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, usize)> = report
        .communities
        .iter()
        .take(top_n)
        .map(|c| (format!("C{}", c.community_id), c.size))
        .collect();

    let max_size = items.iter().map(|(_, s)| *s).max().unwrap_or(1).max(1) as f64;
    let y_max = max_size * 1.15;
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} Louvain Communities ({:?}, Q={:.4})",
        items.len(),
        report.weight_by,
        report.modularity
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| LouvainError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| LouvainError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Community size (nodes)")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{:.0}", y)
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| LouvainError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = CYAN.mix(0.78).filled();

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, size))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *size as f64)], bar_style)
        }))
        .map_err(|e| LouvainError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let label_style = TextStyle::from(("sans-serif", 14).into_font()).color(&BLACK);

    chart
        .draw_series(items.iter().enumerate().map(|(i, (label, _))| {
            let center_x = i as f64 + 0.42;
            let label_y = y_min * 0.55;
            Text::new(label.clone(), (center_x, label_y), label_style.clone())
        }))
        .map_err(|e| LouvainError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| LouvainError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}