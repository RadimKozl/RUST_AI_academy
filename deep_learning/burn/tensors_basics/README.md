# Burn Tensor Basics & LeNet-CIFAR (`tensors_basics`)

Part of the **RUST_AI_academy** deep learning series, migrated from PyTorch-style tensor and CNN tutorials to idiomatic **Burn 0.22.1** using the non-generic `Device` API (`Device::flex()` and `Device::flex().autodiff()`).

## Project Layout

```text
tensors_basics/
├── Cargo.toml
├── src/
│   ├── lib.rs                 # Shared utilities: seeded_rand_2d, broadcast_and_reshape, LeNetCifar
│   ├── bin/
│   │   ├── 01_tensors_intro.rs
│   │   └── 02_lenet_cifar.rs
│   └── tests/
│       └── lenet_shapes.rs    # Shape checks and deterministic fixed-batch loss test
```

> Note: If your binary sources are placed directly under `src/` instead of `src/bin/`, make sure the `[[bin]]` `path` entries in `Cargo.toml` match their actual locations.

## Key Burn 0.22.1 Patterns Used

- **Device-driven backends & autodiff:** Autodiff is attached to the device (`let train_device = device.clone().autodiff();`) rather than threaded through `<B: Backend>` generics or `Autodiff<Flex>` wrappers.
- **Reproducible seeding:** `device.seed(seed)` in `seeded_rand_2d`.
- **Clean evaluation:** `model.valid()` paired with a plain `Device::flex()` device for inference without autodiff graph overhead.
- **Safe `TensorData` extraction:** Reading scalar `f32` loss values before `loss.backward()` consumes ownership, and checking `i64` / `i32` slices (falling back to `dtype()`) for `argmax` outputs.

## Getting Started

Run from `deep_learning/burn/tensors_basics`:

```bash
# Run unit and integration tests
cargo test

# Run tensor fundamentals demo
cargo run --bin 01_tensors_intro

# Run LeNet CIFAR-10 synthetic training & inference demo
cargo run --bin 02_lenet_cifar
```

For heavier loops or benchmarking, use `--release`:

```bash
cargo run --release --bin 02_lenet_cifar
```

## Optional Features

`Cargo.toml` defines feature flags for `flex` (default, including `burn/train`) and `wgpu`:

```bash
cargo check --all-targets --features flex
```

## References

- [Burn Framework Documentation](https://burn.dev/docs/burn/)
- [Burn 0.22.0 Release Notes](https://tracel.ai/blog/release-0.22.0/)
- [RUST AI Academy Repository](https://github.com/RadimKozl/RUST_AI_academy)