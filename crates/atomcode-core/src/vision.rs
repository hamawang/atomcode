//! Vision/multimodal helpers — image encoding and media type detection.

use std::path::Path;

use anyhow::Result;
use base64::Engine;

use crate::conversation::message::ImageContent;

/// Maximum image file size (20 MB).
const MAX_IMAGE_SIZE: u64 = 20 * 1024 * 1024;

/// Supported image extensions.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];

/// Check if a file extension is a supported image format.
pub fn is_image_extension(ext: &str) -> bool {
    IMAGE_EXTENSIONS.contains(&ext.to_lowercase().as_str())
}

/// Detect media type from file extension.
pub fn media_type_from_ext(ext: &str) -> Option<&'static str> {
    match ext.to_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// Read an image file and encode it as base64 ImageContent.
/// Returns error if file is too large or not a supported format.
/// Validation is extension-based (not magic-byte), which is sufficient:
/// the data goes to an LLM API that does its own content-type validation,
/// and a non-image file with a .png extension is harmless (API rejects it).
pub fn encode_image_file(path: &Path) -> Result<ImageContent> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");

    let media_type = media_type_from_ext(ext)
        .ok_or_else(|| anyhow::anyhow!("Unsupported image format: .{}", ext))?;

    let metadata = std::fs::metadata(path)?;
    if metadata.len() > MAX_IMAGE_SIZE {
        anyhow::bail!(
            "Image too large: {} bytes (max {} MB)",
            metadata.len(),
            MAX_IMAGE_SIZE / 1024 / 1024
        );
    }

    let bytes = std::fs::read(path)?;
    let data = base64::engine::general_purpose::STANDARD.encode(&bytes);

    Ok(ImageContent {
        media_type: media_type.to_string(),
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_image_extension() {
        assert!(is_image_extension("png"));
        assert!(is_image_extension("PNG"));
        assert!(is_image_extension("jpg"));
        assert!(is_image_extension("jpeg"));
        assert!(is_image_extension("gif"));
        assert!(is_image_extension("webp"));
        assert!(!is_image_extension("rs"));
        assert!(!is_image_extension("txt"));
        assert!(!is_image_extension("svg"));
    }

    #[test]
    fn test_media_type_from_ext() {
        assert_eq!(media_type_from_ext("png"), Some("image/png"));
        assert_eq!(media_type_from_ext("JPG"), Some("image/jpeg"));
        assert_eq!(media_type_from_ext("jpeg"), Some("image/jpeg"));
        assert_eq!(media_type_from_ext("gif"), Some("image/gif"));
        assert_eq!(media_type_from_ext("webp"), Some("image/webp"));
        assert_eq!(media_type_from_ext("bmp"), None);
    }

    #[test]
    fn test_encode_small_image() {
        // Create a minimal 1x1 PNG (67 bytes)
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.png");
        // Minimal valid PNG: 8-byte signature + IHDR + IDAT + IEND
        let png_bytes: Vec<u8> = vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG signature
            0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, // IHDR chunk
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, // 1x1
            0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xDE, // color type, CRC
            0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, // IDAT chunk
            0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, // compressed data
            0x00, 0x02, 0x00, 0x01, 0xE2, 0x21, 0xBC, 0x33, // CRC
            0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, // IEND chunk
            0xAE, 0x42, 0x60, 0x82,                         // CRC
        ];
        std::fs::write(&path, &png_bytes).unwrap();

        let result = encode_image_file(&path).unwrap();
        assert_eq!(result.media_type, "image/png");
        assert!(!result.data.is_empty());
        // Verify round-trip
        let decoded = base64::engine::general_purpose::STANDARD.decode(&result.data).unwrap();
        assert_eq!(decoded, png_bytes);
    }

    #[test]
    fn test_encode_unsupported_format() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.bmp");
        std::fs::write(&path, b"fake bmp").unwrap();
        assert!(encode_image_file(&path).is_err());
    }

    #[test]
    fn test_encode_nonexistent_file() {
        let path = Path::new("/nonexistent/image.png");
        assert!(encode_image_file(path).is_err());
    }
}
