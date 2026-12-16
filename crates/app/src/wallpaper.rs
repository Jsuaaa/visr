//! Turns the configured wallpaper file into pixels ready to draw. No GPUI here except the final
//! conversion.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::RenderImage;
use image::imageops::FilterType;
use image::{Frame, ImageReader, Limits, RgbaImage};

/// Largest width or height we agree to decode, so a hostile file can't ask for a huge buffer.
const MAX_DIMENSION: u32 = 16_384;
/// Decoder memory budget: 512 MiB.
const MAX_ALLOC: u64 = 512 * 1024 * 1024;
/// Long edge of a sharp wallpaper, enough for a 4K display.
const SHARP_LONG_EDGE: u32 = 3840;
/// Long edge of a blurred wallpaper. Blur hides the detail, so a small image is blurred and
/// stretched by the GPU, which is far cheaper than blurring a large one.
const BLURRED_LONG_EDGE: u32 = 960;
/// Gaussian sigma applied to the small image when blur is on.
const BLUR_SIGMA: f32 = 24.0;

/// Why the wallpaper couldn't be loaded. Each variant carries the file and the reason.
#[derive(Debug)]
pub(crate) enum WallpaperError {
  Read(PathBuf, String),
  Decode(PathBuf, String),
}

impl fmt::Display for WallpaperError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let (Self::Read(path, why) | Self::Decode(path, why)) = self;
    write!(
      f,
      "Couldn't read the wallpaper {}: {why}. Choose another image in Appearance.",
      path.display()
    )
  }
}

/// Decodes the image at `path`, downscales it and, when `blur` is on, blurs it. Blocking: run it
/// on the background executor.
pub(crate) fn prepare(path: &Path, blur: bool) -> Result<RgbaImage, WallpaperError> {
  let mut limits = Limits::default();
  limits.max_image_width = Some(MAX_DIMENSION);
  limits.max_image_height = Some(MAX_DIMENSION);
  limits.max_alloc = Some(MAX_ALLOC);

  let mut reader = ImageReader::open(path)
    .map_err(|e| WallpaperError::Read(path.to_path_buf(), e.to_string()))?
    .with_guessed_format()
    .map_err(|e| WallpaperError::Read(path.to_path_buf(), e.to_string()))?;
  reader.limits(limits);
  let decoded = reader
    .decode()
    .map_err(|e| WallpaperError::Decode(path.to_path_buf(), e.to_string()))?;

  let long_edge = if blur {
    BLURRED_LONG_EDGE
  } else {
    SHARP_LONG_EDGE
  };
  let sized = if decoded.width().max(decoded.height()) > long_edge {
    decoded.resize(long_edge, long_edge, FilterType::Triangle)
  } else {
    decoded
  };
  let sized = if blur {
    sized.fast_blur(BLUR_SIGMA)
  } else {
    sized
  };
  Ok(sized.into_rgba8())
}

/// Wraps decoded pixels for GPUI, which wants BGRA, so red and blue swap places.
pub(crate) fn to_render_image(mut pixels: RgbaImage) -> Arc<RenderImage> {
  for pixel in pixels.pixels_mut() {
    pixel.0.swap(0, 2);
  }
  Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Writes a blank PNG of the given size in a folder unique to `name` and returns its path.
  fn png(name: &str, width: u32, height: u32) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("visr-wallpaper-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp folder");
    let path = dir.join("wallpaper.png");
    image::RgbaImage::new(width, height)
      .save(&path)
      .expect("write png");
    path
  }

  #[test]
  fn prepare_reads_a_small_png() {
    let pixels = prepare(&png("small", 64, 32), false).expect("decodes");
    assert_eq!(pixels.dimensions(), (64, 32));
  }

  #[test]
  fn prepare_downscales_large_images() {
    let pixels = prepare(&png("large", 5000, 2000), false).expect("decodes");
    assert_eq!(pixels.width(), 3840);
    assert_eq!(pixels.height(), 1536);
  }

  #[test]
  fn prepare_blurred_is_small() {
    let pixels = prepare(&png("blur", 2000, 1000), true).expect("decodes");
    assert_eq!(pixels.dimensions(), (960, 480));
  }

  #[test]
  fn prepare_rejects_non_image() {
    let path = png("junk", 1, 1);
    std::fs::write(&path, b"not an image").expect("write junk");
    assert!(matches!(
      prepare(&path, false),
      Err(WallpaperError::Decode(..))
    ));
  }

  #[test]
  fn prepare_reports_a_missing_file() {
    let path = std::env::temp_dir().join("visr-wallpaper-missing.png");
    let err = prepare(&path, false).expect_err("missing");
    assert!(matches!(err, WallpaperError::Read(..)));
    assert!(
      err
        .to_string()
        .ends_with("Choose another image in Appearance.")
    );
  }

  #[test]
  fn to_render_image_swaps_red_and_blue() {
    let pixels = image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 4]));
    let render = to_render_image(pixels);
    assert_eq!(render.as_bytes(0), Some(&[3, 2, 1, 4][..]));
  }
}
