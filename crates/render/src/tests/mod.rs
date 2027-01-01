mod bad_icon;
pub(crate) static MEASURE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

mod bounded;
mod clip;
mod color;
mod draw;
mod edge;
mod image;
mod italic;
mod layers;
mod rotate;
mod shape;
mod text;
mod text_layout;
mod text_weight;
