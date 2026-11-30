//! The application icon: Lyric's badge from `brand/icons` (all rights reserved, see
//! `brand/LICENSE-BRAND.md`). The `.exe` resource, the packaged icons and this runtime window
//! icon are the same files; `brand/build.py` makes them from the artist's source art.

/// The 256 px badge, embedded.
const ICON_256: &[u8] = include_bytes!("../../../brand/icons/beast-studio-256.png");
/// The 32 px small mark, embedded (the title-area wordmark).
pub const ICON_32: &[u8] = include_bytes!("../../../brand/icons/beast-studio-32.png");

/// Decodes an embedded PNG to RGBA.
pub fn decode_png(bytes: &[u8]) -> Option<egui::ColorImage> {
    let im = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let size = [im.width() as usize, im.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, im.as_raw()))
}

/// The window icon for `egui::ViewportBuilder::with_icon`.
pub fn viewport_icon() -> egui::IconData {
    match image::load_from_memory_with_format(ICON_256, image::ImageFormat::Png) {
        Ok(im) => {
            let im = im.into_rgba8();
            egui::IconData {
                width: im.width(),
                height: im.height(),
                rgba: im.into_raw(),
            }
        }
        Err(_) => egui::IconData::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_icon_is_the_256_badge_with_transparent_corners() {
        let i = viewport_icon();
        assert_eq!((i.width, i.height), (256, 256));
        assert_eq!(i.rgba.len(), 256 * 256 * 4);
        assert_eq!(i.rgba[3], 0, "the corner is transparent");
        let mid = (128 * 256 + 128) * 4;
        assert_eq!(i.rgba[mid + 3], 255, "the middle is opaque");
    }

    #[test]
    fn the_shipped_ico_holds_all_six_sizes() {
        let ico = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../brand/icons/beast-studio.ico"
        ))
        .unwrap();
        assert_eq!(&ico[..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 6);
        for size in [16u32, 32, 48, 64, 128, 256] {
            let png = std::fs::read(format!(
                "{}/../../brand/icons/beast-studio-{size}.png",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap();
            let im = decode_png(&png).unwrap();
            assert_eq!(im.size, [size as usize; 2]);
        }
    }
}
