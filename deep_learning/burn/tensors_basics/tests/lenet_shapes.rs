use burn::{
    nn::loss::CrossEntropyLossConfig,
    optim::{GradientsParams, SgdConfig, momentum::MomentumConfig},
    prelude::*,
    tensor::{Device, Distribution, Int},
};
use tensors_basics::{LeNetCifar, broadcast_and_reshape};

#[test]
fn lenet_cifar_output_shape_is_batch_by_10() {
    let device = Device::flex();
    let model = LeNetCifar::new(&device);
    let x = Tensor::<4>::random([2, 3, 32, 32], Distribution::Uniform(0.0, 1.0), &device);
    let out = model.forward(x);
    assert_eq!(out.dims(), [2, 10]);
}

#[test]
fn broadcast_and_reshape_dims_match() {
    let device = Device::flex();
    let (doubled, flat_1d) = broadcast_and_reshape(&device);
    assert_eq!(doubled.dims(), [2, 4]);
    assert_eq!(flat_1d.dims(), [6 * 20 * 20]);
}

#[test]
fn lenet_loss_decreases_on_fixed_batch() {
    let device = Device::flex();
    let train_device = device.clone().autodiff();

    let mut model = LeNetCifar::new(&train_device);
    let mut optim = SgdConfig::new()
        .with_momentum(Some(MomentumConfig::new().with_momentum(0.9)))
        .init();
    let criterion = CrossEntropyLossConfig::new().init(&train_device);

    let images = Tensor::<4>::random(
        [4, 3, 32, 32],
        Distribution::Uniform(-1.0, 1.0),
        &train_device,
    );
    let targets = Tensor::<1, Int>::from_data([0, 1, 2, 3], &train_device);

    let initial_loss = criterion
        .forward(model.forward(images.clone()), targets.clone())
        .into_data()
        .as_slice::<f32>()
        .expect("f32 loss")[0];

    let mut final_loss = initial_loss;
    for _step in 0..25 {
        let loss = criterion.forward(model.forward(images.clone()), targets.clone());
        final_loss = loss
            .clone()
            .into_data()
            .as_slice::<f32>()
            .expect("f32 loss")[0];
        let grads = GradientsParams::from_grads(loss.backward(), &model);
        model = optim.step(0.01, model, grads);
    }

    assert!(
        final_loss < initial_loss,
        "expected loss to decrease: initial={initial_loss}, final={final_loss}"
    );
}