//! The Beast Studio face: Lyric's art from `brand/` (all rights reserved, see
//! `brand/LICENSE-BRAND.md`) and the "BEAST STUDIO" wordmark, drawn from text in Chakra Petch
//! (the wordmark font, [`crate::fonts::wordmark`], used for nothing else). The wordmark takes
//! its colours from the theme; the pictures are the artist's and do not change with it.

use crate::theme::Theme;
use egui::{Color32, Context, FontId, Id, Painter, Pos2, Rect, TextureHandle, Ui, Vec2};

/// Lyric for the splash (`brand/lyric/splash.png`, 629 x 640).
const SPLASH_PNG: &[u8] = include_bytes!("../../../brand/lyric/splash.png");
/// Lyric for About (`brand/lyric/about.png`, 249 x 256).
const ABOUT_PNG: &[u8] = include_bytes!("../../../brand/lyric/about.png");

/// Which picture.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Art {
    /// The splash screen's Lyric.
    Splash,
    /// The About window's Lyric.
    About,
    /// The small mark in the title area.
    Mark,
}

impl Art {
    fn bytes(self) -> &'static [u8] {
        match self {
            Art::Splash => SPLASH_PNG,
            Art::About => ABOUT_PNG,
            Art::Mark => crate::icon::ICON_32,
        }
    }
    fn key(self) -> &'static str {
        match self {
            Art::Splash => "ph_brand_splash",
            Art::About => "ph_brand_about",
            Art::Mark => "ph_brand_mark",
        }
    }
}

/// The picture as a texture, decoded once per context.
pub fn texture(ctx: &Context, art: Art) -> Option<TextureHandle> {
    let id = Id::new(art.key());
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(t);
    }
    let img = crate::icon::decode_png(art.bytes())?;
    let t = ctx.load_texture(art.key(), img, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

/// The aspect (width / height) of a picture, from its embedded bytes' header.
pub fn aspect(art: Art) -> f32 {
    let b = art.bytes();
    // PNG: IHDR width and height at bytes 16..24
    let w = u32::from_be_bytes([b[16], b[17], b[18], b[19]]) as f32;
    let h = u32::from_be_bytes([b[20], b[21], b[22], b[23]]) as f32;
    w / h
}

/// Paints a picture filling `rect`, faded by `alpha`.
pub fn paint_art(p: &Painter, rect: Rect, art: Art, alpha: f32) {
    if let Some(t) = texture(p.ctx(), art) {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        p.image(t.id(), rect, uv, crate::theme::picture_tint(alpha));
    }
}

/// The two words of the wordmark: the first in text colour, the second in the accent.
pub const FIRST: &str = "BEAST";
pub const SECOND: &str = "STUDIO";

/// The wordmark in the title area: the small mark, BEAST in text colour, STUDIO in the accent.
pub fn wordmark(ui: &mut Ui, theme: &Theme) {
    let c = &theme.colors;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover());
        paint_art(ui.painter(), rect, Art::Mark, 1.0);
        ui.add_space(7.0);
        ui.label(
            egui::RichText::new(FIRST)
                .font(FontId::new(15.0, crate::fonts::wordmark()))
                .extra_letter_spacing(2.0)
                .color(c.text),
        );
        ui.add_space(5.0);
        ui.label(
            egui::RichText::new(SECOND)
                .font(FontId::new(15.0, crate::fonts::wordmark()))
                .extra_letter_spacing(2.0)
                .color(c.accent),
        );
    });
}

/// Where a word's letters go: `(x of each letter, total width)`, tracked by `track`.
fn spaced(p: &Painter, word: &str, font: &FontId, track: f32) -> (Vec<f32>, f32) {
    let mut xs = Vec::new();
    let mut x = 0.0;
    for ch in word.chars() {
        xs.push(x);
        let g = p.layout_no_wrap(ch.to_string(), font.clone(), Color32::PLACEHOLDER);
        x += g.size().x + track;
    }
    (xs, (x - track).max(0.0))
}

/// Paints one word letter by letter with tracking, left edge at `x0`, centred on `y`.
fn paint_word(p: &Painter, word: &str, font: &FontId, track: f32, x0: f32, y: f32, col: Color32) {
    let (xs, _) = spaced(p, word, font, track);
    for (ch, x) in word.chars().zip(xs) {
        let g = p.layout_no_wrap(ch.to_string(), font.clone(), col);
        p.galley(Pos2::new(x0 + x, y - g.size().y / 2.0), g, col);
    }
}

/// The big wordmark: BEAST over STUDIO, left edge at `left`, the pair centred on `y`.
/// Returns the width of the wider word.
pub fn paint_wordmark(p: &Painter, left: f32, y: f32, size: f32, theme: &Theme, alpha: f32) -> f32 {
    let c = &theme.colors;
    let font = FontId::new(size, crate::fonts::wordmark());
    let track = size * 0.14;
    let (_, wa) = spaced(p, FIRST, &font, track);
    let (_, wb) = spaced(p, SECOND, &font, track);
    let line = size * 1.15;
    paint_word(
        p,
        FIRST,
        &font,
        track,
        left,
        y - line / 2.0,
        c.text.gamma_multiply(alpha),
    );
    paint_word(
        p,
        SECOND,
        &font,
        track,
        left,
        y + line / 2.0,
        c.accent.gamma_multiply(alpha),
    );
    wa.max(wb)
}

/// The width the big wordmark takes at `size` (for centring a picture beside it).
pub fn wordmark_width(p: &Painter, size: f32) -> f32 {
    let font = FontId::new(size, crate::fonts::wordmark());
    let track = size * 0.14;
    spaced(p, FIRST, &font, track)
        .1
        .max(spaced(p, SECOND, &font, track).1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pictures_decode_and_keep_their_shape() {
        let ctx = Context::default();
        for art in [Art::Splash, Art::About, Art::Mark] {
            assert!(texture(&ctx, art).is_some(), "{art:?}");
            let a = aspect(art);
            assert!((0.8..=1.25).contains(&a), "{art:?}: {a}");
        }
    }
}
