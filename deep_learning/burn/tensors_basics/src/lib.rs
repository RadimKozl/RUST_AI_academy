use burn::{
    nn::{
        Linear, LinearConfig, Relu,
        conv::{Conv2d, Conv2dConfig},
        pool::{MaxPool2d, MaxPool2dConfig},
    },
    prelude::*,
    tensor::{Device, Distribution},
};

/// Reproducible random tensors via device seeding.
pub fn seeded_rand_2d(shape: [usize; 2], seed: u64, device: &Device) -> Tensor<2> {
    device.seed(seed);
    Tensor::<2>::random(shape, Distribution::Uniform(0.0, 1.0), device)
}

/// Broadcasting and reshape example analogous to the PyTorch tensor tutorial.
pub fn broadcast_and_reshape(device: &Device) -> (Tensor<2>, Tensor<1>) {
    let rand = Tensor::<2>::random([2, 4], Distribution::Uniform(0.0, 1.0), device);
    let scale = Tensor::<2>::ones([1, 4], device) * 2.0;
    let doubled = rand * scale;

    let output_3d = Tensor::<3>::ones([6, 20, 20], device);
    let flat_1d = output_3d.reshape([6 * 20 * 20]);
    (doubled, flat_1d)
}

/// LeNet variant for 3-channel 32x32 images (CIFAR-10).
#[derive(Module, Debug)]
pub struct LeNetCifar {
    conv1: Conv2d,
    conv2: Conv2d,
    pool: MaxPool2d,
    fc1: Linear,
    fc2: Linear,
    fc3: Linear,
    activation: Relu,
}

impl LeNetCifar {
    pub fn new(device: &Device) -> Self {
        Self {
            conv1: Conv2dConfig::new([3, 6], [5, 5]).init(device),
            conv2: Conv2dConfig::new([6, 16], [5, 5]).init(device),
            pool: MaxPool2dConfig::new([2, 2]).with_strides([2, 2]).init(),
            fc1: LinearConfig::new(16 * 5 * 5, 120).init(device),
            fc2: LinearConfig::new(120, 84).init(device),
            fc3: LinearConfig::new(84, 10).init(device),
            activation: Relu::new(),
        }
    }

    pub fn forward(&self, x: Tensor<4>) -> Tensor<2> {
        let x = self.pool.forward(self.activation.forward(self.conv1.forward(x)));
        let x = self.pool.forward(self.activation.forward(self.conv2.forward(x)));
        let [batch, c, h, w] = x.dims();
        let x = x.reshape([batch, c * h * w]);
        let x = self.activation.forward(self.fc1.forward(x));
        let x = self.activation.forward(self.fc2.forward(x));
        self.fc3.forward(x)
    }
}