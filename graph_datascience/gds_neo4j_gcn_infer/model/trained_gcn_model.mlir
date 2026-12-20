// Trained GCN (Graph Convolutional Network) exported to MLIR
// in_dim=5, hidden_dim=10, pos_weight=25.000000, best_threshold=0.5000
module @trained_gcn_module {
  func.func @gcn_node_logits(%x: tensor<?x5xf64>, %norm_adj: tensor<?x?xf64>) -> tensor<?xf64> {
    %w_proj = arith.constant dense<[[0.05760074, -0.24854955, -0.21564209, -0.09362217, -0.33957343, 0.26012584, -0.21135159, 0.36073790, -0.04730806, 0.26596820], [0.34337460, 0.00568066, 0.00417807, -0.02928785, 0.10166961, -0.21560308, -0.29156732, 0.04710659, -0.30541013, 0.10650443], [0.62727379, -0.30698040, 0.01831615, 0.01372140, -0.28669571, -0.17289430, 0.17118318, 0.02541132, 0.40573261, 0.08357422], [0.61747841, 0.24942541, 0.03850846, 0.12815668, 0.11911198, -0.09821875, -0.32510134, -0.36335657, 0.27484548, -0.35917870], [-0.09851259, -0.25719955, -0.12823562, 0.26398676, 0.09210750, -0.12040813, -0.29872658, -0.09124487, -0.07621298, 0.39301268]]> : tensor<5x10xf64>
    %w_out = arith.constant dense<[0.82327325, -0.12953372, -0.25746707, -0.17464582, 0.02855210, 0.01608543, -0.23779221, -0.39014536, 0.32137543, -0.34731432]> : tensor<10xf64>
    %b_out = arith.constant -1.41381788 : f64
    %threshold = arith.constant 0.500000 : f64
    %xw = linalg.matmul ins(%x, %w_proj : tensor<?x5xf64>, tensor<5x10xf64>) outs(%x : tensor<?x10xf64>) -> tensor<?x10xf64>
    %logits = "gcn.conv_classifier"(%xw, %norm_adj, %w_out, %b_out, %threshold) : (tensor<?x10xf64>, tensor<?x?xf64>, tensor<10xf64>, f64, f64) -> tensor<?xf64>
    return %logits : tensor<?xf64>
  }
}
