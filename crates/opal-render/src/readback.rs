//! Copying frames back to the CPU, and encoding them as PNG.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

/// The format of offscreen targets that can be read back: the one Slint can
/// also import as a texture (output rule 7).
pub const READBACK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// How long [`Readback::wait`] waits for a copy before giving up.
const WAIT_LIMIT: Duration = Duration::from_secs(30);

/// Why a readback or PNG encoding failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadbackError(pub String);

impl fmt::Display for ReadbackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "reading the frame back failed: {}", self.0)
    }
}

impl std::error::Error for ReadbackError {}

/// A frame in CPU memory: tightly packed RGBA rows, top to bottom.
#[derive(Clone, PartialEq, Eq)]
pub struct RgbaImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

impl fmt::Debug for RgbaImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RgbaImage")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl RgbaImage {
    /// The pixel at (`x`, `y`).
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }

    /// Encodes the image as a PNG file.
    pub fn to_png(&self) -> Result<Vec<u8>, ReadbackError> {
        self.encoded(png::Compression::Balanced)
    }

    /// Encodes the image as a PNG file several times sooner than
    /// [`Self::to_png`], and a little larger: for pictures made in bulk
    /// and kept on this computer.
    pub fn to_png_fast(&self) -> Result<Vec<u8>, ReadbackError> {
        self.encoded(png::Compression::Fast)
    }

    fn encoded(&self, compression: png::Compression) -> Result<Vec<u8>, ReadbackError> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_compression(compression);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        // The values are non-linear sRGB.
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut writer = encoder
            .write_header()
            .map_err(|error| ReadbackError(error.to_string()))?;
        writer
            .write_image_data(&self.pixels)
            .map_err(|error| ReadbackError(error.to_string()))?;
        writer
            .finish()
            .map_err(|error| ReadbackError(error.to_string()))?;
        Ok(out)
    }

    /// Decodes an 8-bit RGBA PNG, for tests and tools.
    pub fn from_png(bytes: &[u8]) -> Result<Self, ReadbackError> {
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder
            .read_info()
            .map_err(|error| ReadbackError(error.to_string()))?;
        let size = reader
            .output_buffer_size()
            .ok_or_else(|| ReadbackError("image too large".into()))?;
        let mut pixels = vec![0; size];
        let info = reader
            .next_frame(&mut pixels)
            .map_err(|error| ReadbackError(error.to_string()))?;
        if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
            return Err(ReadbackError("expected 8-bit RGBA".into()));
        }
        pixels.truncate(info.buffer_size());
        Ok(Self {
            width: info.width,
            height: info.height,
            pixels,
        })
    }
}

/// Bytes per row of a buffer copy, padded to wgpu's alignment.
#[must_use]
pub fn padded_row(width: u32) -> u32 {
    (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

const PENDING: u8 = 0;
const READY: u8 = 1;
const FAILED: u8 = 2;

/// A copy of a texture on its way back to the CPU. Record it with
/// [`Readback::record`], submit, then call [`Readback::map`] and poll the
/// device until [`Readback::try_take`] returns the image. Nothing here
/// blocks, so a render thread can collect it on a later frame.
pub struct Readback {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    state: Arc<AtomicU8>,
}

impl Readback {
    /// Records a copy of `texture`, which must be `Rgba8Unorm` with
    /// `COPY_SRC` usage, into `encoder`.
    #[must_use]
    pub fn record(
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
    ) -> Self {
        let (width, height) = (texture.width(), texture.height());
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(padded_row(width) * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row(width)),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        Self {
            buffer,
            width,
            height,
            state: Arc::new(AtomicU8::new(PENDING)),
        }
    }

    /// Starts mapping the buffer. Call after the copy has been submitted.
    pub fn map(&self) {
        let state = self.state.clone();
        self.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                state.store(
                    if result.is_ok() { READY } else { FAILED },
                    Ordering::Release,
                );
            });
    }

    /// Returns the image once the GPU has finished the copy, or `None` if it
    /// has not yet. Someone must poll the device for this to make progress.
    #[must_use]
    pub fn try_take(&self) -> Option<Result<RgbaImage, ReadbackError>> {
        match self.state.load(Ordering::Acquire) {
            PENDING => None,
            FAILED => Some(Err(ReadbackError("the buffer could not be mapped".into()))),
            _ => Some(self.copy_out()),
        }
    }

    /// Waits for the copy and returns the image. Blocks the calling thread
    /// until the GPU is idle, so do not call it from a render thread.
    pub fn wait(self, device: &wgpu::Device) -> Result<RgbaImage, ReadbackError> {
        self.map();
        // A poll can come back with the GPU idle before the mapping's
        // callback has run (seen on Metal under load), so poll until it has,
        // for as long as a frame could reasonably take.
        let deadline = Instant::now() + WAIT_LIMIT;
        loop {
            let polled = device.poll(wgpu::PollType::wait_indefinitely());
            if let Some(image) = self.try_take() {
                return image;
            }
            if let Err(error) = polled
                && !matches!(error, wgpu::PollError::Timeout)
            {
                return Err(ReadbackError(error.to_string()));
            }
            if Instant::now() >= deadline {
                return Err(ReadbackError("the copy did not finish".into()));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn copy_out(&self) -> Result<RgbaImage, ReadbackError> {
        let stride = padded_row(self.width) as usize;
        let row = self.width as usize * 4;
        let mut pixels = Vec::with_capacity(row * self.height as usize);
        {
            let mapped = self
                .buffer
                .slice(..)
                .get_mapped_range()
                .map_err(|error| ReadbackError(error.to_string()))?;
            for y in 0..self.height as usize {
                pixels.extend_from_slice(&mapped[y * stride..y * stride + row]);
            }
        }
        self.buffer.unmap();
        Ok(RgbaImage {
            width: self.width,
            height: self.height,
            pixels,
        })
    }
}

/// Creates a texture that can be composited into and read back.
#[must_use]
pub fn readable_target(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("readable target"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: READBACK_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_round_trip() {
        let image = RgbaImage {
            width: 3,
            height: 2,
            pixels: (0..24).collect(),
        };
        let png = image.to_png().unwrap();
        assert_eq!(&png[1..4], b"PNG");
        assert_eq!(RgbaImage::from_png(&png).unwrap(), image);
        assert_eq!(image.pixel(1, 1), [16, 17, 18, 19]);
    }

    #[test]
    fn rows_are_padded_to_256_bytes() {
        assert_eq!(padded_row(1), 256);
        assert_eq!(padded_row(64), 256);
        assert_eq!(padded_row(65), 512);
    }
}
