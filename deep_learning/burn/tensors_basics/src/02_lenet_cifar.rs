use burn::{
    nn::loss::CrossEntropyLossConfig,
    optim::{GradientsParams, SgdConfig, momentum::MomentumConfig},
    prelude::*,
    tensor::{Device, Distribution, Int},
};
use tensors_basics::LeNetCifar;

fn main() {
    // Autodiff is a property of the device, not of the tensor or module type.
    let device = Device::flex();
    let train_device = device.clone().autodiff();

    let mut model = LeNetCifar::new(&train_device);
    let mut optim = SgdConfig::new()
        .with_momentum(Some(MomentumConfig::new().with_momentum(0.9)))
        .init();
    let criterion = CrossEntropyLossConfig::new().init(&train_device);

    // Initial synthetic step [batch=4, channels=3, 32, 32]
    let images = Tensor::<4>::random(
        [4, 3, 32, 32],
        Distribution::Uniform(-1.0, 1.0),
        &train_device,
    );
    let targets = Tensor::<1, Int>::from_data([0, 1, 2, 3], &train_device);

    let logits = model.forward(images);
    let loss = criterion.forward(logits, targets);

    let loss_data = loss.clone().into_data();
    match loss_data.as_slice::<f32>() {
        Ok([val, ..]) => println!("loss: {val:.4}"),
        Ok(_) => println!("loss: <empty>"),
        Err(err) => println!("loss: <unreadable: {err:?}>"),
    }

    let grads = GradientsParams::from_grads(loss.backward(), &model);
    model = optim.step(0.001, model, grads);

    // Short sanity loop to verify weights and optimizer steps across synthetic batches
    let mut last_loss = 0.0_f32;
    for _step in 0..20 {
        let images = Tensor::<4>::random(
            [4, 3, 32, 32],
            Distribution::Uniform(-1.0, 1.0),
            &train_device,
        );
        let targets = Tensor::<1, Int>::from_data([0, 1, 2, 3], &train_device);

        let logits = model.forward(images);
        let loss = criterion.forward(logits, targets);

        let loss_data = loss.clone().into_data();
        if let Ok([val, ..]) = loss_data.as_slice::<f32>() {
            last_loss = *val;
        }

        let grads = GradientsParams::from_grads(loss.backward(), &model);
        model = optim.step(0.01, model, grads);
    }
    println!("loss after 20 synthetic steps: {last_loss:.4}");

    // Evaluation without an autodiff graph (plain device)
    let valid_model = model.valid();
    let test_batch = Tensor::<4>::random(
        [4, 3, 32, 32],
        Distribution::Uniform(-1.0, 1.0),
        &device,
    );
    let preds = valid_model.forward(test_batch).argmax(1);
    println!("preds shape: {:?}", preds.shape());

    let preds_data = preds.into_data();
    if let Ok(vals) = preds_data.as_slice::<i64>() {
        println!("preds (i64): {vals:?}");
    } else if let Ok(vals) = preds_data.as_slice::<i32>() {
        println!("preds (i32): {vals:?}");
    } else {
        println!("preds dtype: {:?}", preds_data.dtype());
    }
}