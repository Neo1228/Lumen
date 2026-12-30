//! Error types of the host: command line, scripts, window and GPU setup.

use thiserror::Error;

/// Failure of [`run`](crate::run). Every variant keeps its cause as `source`.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum RunError {
    /// The command line was not understood.
    #[error(transparent)]
    Usage(#[from] UsageError),
    /// `--scene` named a modifier the app does not define.
    #[error("unknown scene: {0}")]
    UnknownScene(String),
    /// The scene could not reach the state it shows, so no output was written.
    #[error("scene failed: {0}")]
    SceneFailed(String),
    /// A `--script` file could not be replayed.
    #[error(transparent)]
    Script(#[from] ScriptError),
    /// Rendering or writing a snapshot failed.
    #[error(transparent)]
    Render(#[from] lumen_render::RenderError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The OS event loop could not start or ended with an error.
    #[error("event loop: {0}")]
    EventLoop(#[from] winit::error::EventLoopError),
    /// The OS refused to create the window.
    #[error("window: {0}")]
    Window(#[from] winit::error::OsError),
    /// The window's GPU surface could not be created.
    #[error("surface: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    /// No GPU adapter can present to the window.
    #[error("no usable GPU adapter: {0}")]
    Adapter(#[from] wgpu::RequestAdapterError),
    /// The adapter refused to create a device.
    #[error("GPU device request failed: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    /// The GPU rejected the surface configuration or texture.
    #[error("surface validation error")]
    SurfaceValidation,
}

/// A command line the host rejects. Messages are the text printed to the user.
#[derive(Debug, Error, PartialEq)]
#[non_exhaustive]
pub enum UsageError {
    #[error("{flag} requires {expected}")]
    MissingValue {
        flag: &'static str,
        expected: &'static str,
    },
    #[error("invalid {flag}: {value}")]
    InvalidValue { flag: &'static str, value: String },
    #[error("--at must be between 0 and {max} seconds")]
    AtOutOfRange { max: f64 },
    #[error("--scale must be a positive finite number")]
    ScaleNotPositive,
    #[error("--size must be positive and finite")]
    SizeNotPositive,
    #[error("unknown argument: {0} (try --help)")]
    UnknownArgument(String),
    #[error("--size {width}x{height} at --scale {scale} must give 1..={max} pixels per side")]
    SurfaceOutOfRange {
        width: f32,
        height: f32,
        scale: f32,
        max: f32,
    },
}

/// A `--script` file that cannot be replayed.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ScriptError {
    #[error("script is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("script must be a JSON array or {{\"events\": [...]}}")]
    NotAnEventList,
    #[error("{event} event needs {needs}")]
    MissingField {
        event: &'static str,
        needs: &'static str,
    },
    #[error("key not found: {0}")]
    KeyNotFound(String),
    #[error("{query} matches several elements: {keys}")]
    Ambiguous { query: String, keys: String },
    #[error("expect failed: {0}")]
    ExpectationFailed(String),
    #[error("scroll container not found: {0}")]
    ScrollContainerNotFound(String),
    #[error("unsupported script event: {0}")]
    UnsupportedEvent(String),
}
