use thiserror::Error;

/// Failure of a render or readback call. Variants keep the underlying typed
/// error as `source`, so callers can match on the cause instead of parsing text.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum RenderError {
    /// No GPU adapter could be opened (headless host without a GPU, driver missing).
    #[error("no usable GPU adapter: {0}")]
    Adapter(#[from] wgpu::RequestAdapterError),
    /// The adapter refused to create a device.
    #[error("GPU device request failed: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    /// A render target dimension is zero or larger than the device supports.
    #[error("{width}x{height} px is not a valid render target (1..={max} per side)")]
    InvalidSize { width: u32, height: u32, max: u32 },
    /// Waiting for the GPU to finish a submission failed.
    #[error("waiting for the GPU failed: {0}")]
    Poll(#[from] wgpu::PollError),
    /// Mapping the readback buffer failed (device lost, out of memory).
    #[error("mapping the readback buffer failed: {0}")]
    Map(#[from] wgpu::BufferAsyncError),
    /// The mapped readback range could not be read.
    #[error("reading the mapped buffer failed: {0}")]
    MapRange(#[from] wgpu::MapRangeError),
    /// The mapped readback buffer holds fewer bytes than the copy wrote.
    #[error("readback returned {got} bytes, expected {expected}")]
    ShortReadback { got: usize, expected: usize },
    /// Preparing glyphs (atlas upload) failed.
    #[error("text preparation failed: {0}")]
    TextPrepare(#[from] glyphon::PrepareError),
    /// Drawing glyphs failed (atlas out of date).
    #[error("text draw failed: {0}")]
    TextDraw(#[from] glyphon::RenderError),
    /// Writing the snapshot failed.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// Encoding the snapshot as PNG failed.
    #[error("png error: {0}")]
    Png(#[from] png::EncodingError),
    /// The bytes are not a PNG this renderer can show.
    #[error("cannot decode image: {0}")]
    ImageDecode(#[from] png::DecodingError),
    /// The PNG uses a feature this decoder path does not handle.
    #[error("unsupported image: {0}")]
    ImageUnsupported(&'static str),
    /// The image is empty or larger than [`lumen_ui::MAX_IMAGE_SIDE`] per side.
    #[error("{width}x{height} px is not a usable image (1..={max} per side)")]
    ImageSize { width: u32, height: u32, max: u32 },
}

/// `Result` with [`RenderError`] as the default error.
pub type Result<T, E = RenderError> = std::result::Result<T, E>;
