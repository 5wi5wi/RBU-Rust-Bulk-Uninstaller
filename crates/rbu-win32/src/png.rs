//! Small safe PNG helpers built on the crate's existing `image` dependency.

/// Encode straight-alpha RGBA8 pixels as PNG.
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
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

/// Decode a PNG into straight-alpha RGBA8 pixels and its dimensions.
pub fn decode_png_rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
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
}
