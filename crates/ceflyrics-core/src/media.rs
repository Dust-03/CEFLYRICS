//! Tipos de archivo y pedidos por partes. Port de la parte pura de `src/main/media.ts`.

use crate::state::MediaKind;

const MIME_EXTENSIONS: &[(&str, &str)] = &[
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("webp", "image/webp"),
    ("gif", "image/gif"),
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("webm", "video/webm"),
    ("mov", "video/quicktime"),
];

pub const MEDIA_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "mp4", "m4v", "webm", "mov"];
pub const MEDIA_SCHEME: &str = "cef-media";

pub fn kind_for_extension(ext: &str) -> Option<MediaKind> {
    match ext {
        "jpg" | "jpeg" | "png" | "webp" | "gif" => Some(MediaKind::Image),
        "mp4" | "m4v" | "webm" | "mov" => Some(MediaKind::Video),
        _ => None,
    }
}

pub fn mime_for_extension(ext: &str) -> &'static str {
    MIME_EXTENSIONS
        .iter()
        .find(|(candidate, _)| *candidate == ext)
        .map(|(_, mime)| *mime)
        .unwrap_or("application/octet-stream")
}

/// Qué parte del archivo pide el navegador en `Range`. None: el pedido no se puede cumplir (416).
/// El último valor dice si la respuesta es parcial (206).
pub fn parse_range(header: Option<&str>, size: u64) -> Option<(u64, u64, bool)> {
    let whole = Some((0, size, false));
    let Some((first, last)) = header.and_then(|text| text.strip_prefix("bytes=")).and_then(|text| text.split_once('-'))
    else {
        return whole;
    };
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(first) || !digits(last) || (first.is_empty() && last.is_empty()) {
        return whole;
    }
    let number = |text: &str| text.parse::<u64>().unwrap_or(u64::MAX);
    let (start, end) = match (first.is_empty(), last.is_empty()) {
        (true, _) => (size.saturating_sub(number(last)), size),
        (false, true) => (number(first), size),
        (false, false) => (number(first), number(last).saturating_add(1).min(size)),
    };
    (start < end).then(|| (start, end - start, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rangos_como_los_pide_un_video() {
        assert_eq!(parse_range(None, 100), Some((0, 100, false)));
        assert_eq!(parse_range(Some("bytes=0-"), 100), Some((0, 100, true)));
        assert_eq!(parse_range(Some("bytes=10-19"), 100), Some((10, 10, true)));
        assert_eq!(parse_range(Some("bytes=90-500"), 100), Some((90, 10, true)));
        assert_eq!(parse_range(Some("bytes=-20"), 100), Some((80, 20, true)));
        assert_eq!(parse_range(Some("bytes=100-"), 100), None);
        assert_eq!(parse_range(Some("bytes=20-10"), 100), None);
        for ignored in ["bytes=-", "bytes=a-b", "bytes=0-1,5-6", "items=0-1"] {
            assert_eq!(parse_range(Some(ignored), 100), Some((0, 100, false)), "{ignored}");
        }
    }
}
