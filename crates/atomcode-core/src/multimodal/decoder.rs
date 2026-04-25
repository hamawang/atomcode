use std::path::Path;
use anyhow::{Context, Result};

/// Image format types supported for multimodal messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageFormat {
    Jpeg,
    Png,
    Gif,
    WebP,
}

impl ImageFormat {
    /// Detect format from file extension.
    pub fn from_path(path: &Path) -> Option<Self> {
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_lowercase())
            .and_then(|ext| match ext.as_str() {
                "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
                "png" => Some(ImageFormat::Png),
                "gif" => Some(ImageFormat::Gif),
                "webp" => Some(ImageFormat::WebP),
                _ => None,
            })
    }

    /// Get MIME type for the format.
    pub fn mime_type(&self) -> &'static str {
        match self {
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Png => "image/png",
            ImageFormat::Gif => "image/gif",
            ImageFormat::WebP => "image/webp",
        }
    }

    /// Get base64 MIME string for image URL/data URI.
    /// Returns e.g. "image/jpeg" (不含 data: 前缀，调用方在 as_message_part 中拼接完整 data URI).
    pub fn as_base64_mime(&self) -> String {
        self.mime_type().to_string()
    }

    /// Build full data URI for the image.
    pub fn as_data_uri(&self) -> String {
        format!("data:{};base64,{}", self.mime_type(), self.base64_data)
    }
}

/// An image ready to be attached to a multimodal message.
#[derive(Debug, Clone)]
pub struct ParsedImage {
    /// Image format.
    pub format: ImageFormat,
    /// Base64 encoded image data.
    pub base64_data: String,
    /// Optional caption or description from the file name.
    pub caption: Option<String>,
}

impl ParsedImage {
    /// Create a new parsed image.
    pub fn new(format: ImageFormat, base64_data: String, caption: Option<String>) -> Self {
        Self {
            format,
            base64_data,
            caption,
        }
    }

    /// Build a content part for a multimodal message (OpenAI format).
    pub fn as_message_part(&self) -> serde_json::Value {
        let caption = self.caption.clone().unwrap_or_default();
        serde_json::json!({
            "type": "image_url",
            "image_url": {
                "url": format!("data:{};base64,{}", self.format.as_base64_mime(), self.base64_data),
                "detail": "high"
            }
        })
    }
}

/// Decode an image file into a base64-encoded `ParsedImage`.
pub fn parse_image(path: &Path) -> Result<ParsedImage> {
    let format = ImageFormat::from_path(path)
        .with_context(|| format!("Unsupported image format: {:?}", path.extension()))?;
    
    let data = std::fs::read(path)
        .with_context(|| format!("Failed to read image file: {}", path.display()))?;
    
    let base64 = base64_encode(&data);
    let caption = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(String::from);
    
    Ok(ParsedImage::new(format, base64, caption))
}

/// Base64 encode bytes.
pub fn base64_encode(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_image_format_from_path() {
        assert_eq!(
            ImageFormat::from_path(Path::new("photo.jpg")),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(
            ImageFormat::from_path(Path::new("photo.jpeg")),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(
            ImageFormat::from_path(Path::new("image.png")),
            Some(ImageFormat::Png)
        );
        assert_eq!(
            ImageFormat::from_path(Path::new("photo.webp")),
            Some(ImageFormat::WebP)
        );
        assert_eq!(
            ImageFormat::from_path(Path::new("photo.gif")),
            Some(ImageFormat::Gif)
        );
        assert_eq!(
            ImageFormat::from_path(Path::new("photo.bmp")),
            None
        );
    }

    #[test]
    fn test_mime_type() {
        assert_eq!(ImageFormat::Jpeg.mime_type(), "image/jpeg");
        assert_eq!(ImageFormat::Png.mime_type(), "image/png");
        assert_eq!(ImageFormat::Gif.mime_type(), "image/gif");
        assert_eq!(ImageFormat::WebP.mime_type(), "image/webp");
    }

    #[test]
    fn test_as_message_part() {
        let img = ParsedImage::new(
            ImageFormat::Png,
            "test_data".to_string(),
            Some("test image".to_string()),
        );
        let part = img.as_message_part();
        assert_eq!(part["type"], "image_url");
        assert!(part["image_url"]["url"].is_string());
    }
}
