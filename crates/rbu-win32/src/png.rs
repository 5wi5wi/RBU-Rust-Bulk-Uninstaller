//! Small safe PNG helpers built on the crate's existing `image` dependency.

/// Maximum image width or height accepted by PNG encode/decode helpers.
pub const MAX_PNG_DIMENSION: u32 = 4096;
/// Maximum heap allocation permitted while decoding a single PNG (64 MiB).
pub const MAX_PNG_ALLOC_BYTES: u64 = 64 * 1024 * 1024;

/// Encode straight-alpha RGBA8 pixels as PNG.
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || width > MAX_PNG_DIMENSION || height > MAX_PNG_DIMENSION {
        return Err(format!(
            "PNG dimensions {width}x{height} exceed the {MAX_PNG_DIMENSION}x{MAX_PNG_DIMENSION} limit"
        ));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "PNG dimensions are too large".to_owned())?;
    if rgba.len() != expected {
        return Err(format!(
            "RGBA buffer has {} bytes, expected {expected} for {width}x{height}",
            rgba.len()
        ));
    }
    let image = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "RGBA buffer does not match its dimensions".to_owned())?;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(png.into_inner())
}

/// Decode a PNG into straight-alpha RGBA8 pixels and its dimensions, enforcing
/// dimension and allocation limits before decompression allocates pixel buffers.
pub fn decode_png_rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PNG_DIMENSION);
    limits.max_image_height = Some(MAX_PNG_DIMENSION);
    limits.max_alloc = Some(MAX_PNG_ALLOC_BYTES);
    reader.limits(limits);
    let image = reader.decode().map_err(|error| error.to_string())?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok((width, height, rgba.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_rgba_pixels_and_dimensions() {
        let pixels = vec![
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 10, 20, 30, 0,
        ];
        let png = encode_png_rgba(2, 2, &pixels).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let (width, height, decoded) = decode_png_rgba(&png).unwrap();
        assert_eq!((width, height), (2, 2));
        assert_eq!(decoded, pixels);
    }

    #[test]
    fn rejects_buffers_with_the_wrong_length() {
        assert!(encode_png_rgba(2, 2, &[0; 15]).is_err());
        assert!(decode_png_rgba(b"not a png").is_err());
    }

    #[test]
    fn rejects_oversized_png_dimensions_before_allocating() {
        assert!(encode_png_rgba(MAX_PNG_DIMENSION + 1, 1, &[]).is_err());
        // Craft a minimal PNG signature + IHDR claiming 5000x5000 RGBA.
        let mut fake = Vec::from(b"\x89PNG\r\n\x1a\n".as_slice());
        fake.extend_from_slice(&13u32.to_be_bytes());
        let mut ihdr = Vec::from(b"IHDR".as_slice());
        ihdr.extend_from_slice(&5000u32.to_be_bytes());
        ihdr.extend_from_slice(&5000u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        fake.extend_from_slice(&ihdr);
        fake.extend_from_slice(&0u32.to_be_bytes());
        assert!(decode_png_rgba(&fake).is_err());
    }
}
