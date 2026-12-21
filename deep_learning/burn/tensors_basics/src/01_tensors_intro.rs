use burn::{
    prelude::*,
    tensor::{Device, Distribution, Int},
};
use tensors_basics::{broadcast_and_reshape, seeded_rand_2d};

fn main() -> anyhow::Result<()> {
    let device = Device::flex();

    let z = Tensor::<2>::zeros([5, 3], &device);
    let ones_int = Tensor::<2, Int>::ones([5, 3], &device);
    println!("zeros shape: {:?}, ones_int shape: {:?}", z.shape(), ones_int.shape());

    let r1 = seeded_rand_2d([2, 2], 1729, &device);
    let r2 = Tensor::<2>::random([2, 2], Distribution::Uniform(0.0, 1.0), &device);
    let r3 = seeded_rand_2d([2, 2], 1729, &device);
    assert_eq!(r1.to_data(), r3.to_data());
    println!("r2 != r1: {}", r2.to_data() != r1.to_data());

    let a = Tensor::<3>::ones([3, 226, 226], &device);
    let b = a.clone().unsqueeze::<4>();
    let back = b.squeeze_dim::<3>(0);
    assert_eq!(a.shape(), back.shape());

    let (doubled, flat_1d) = broadcast_and_reshape(&device);
    println!("doubled: {:?}, flat_1d: {:?}", doubled.shape(), flat_1d.shape());
    Ok(())
}