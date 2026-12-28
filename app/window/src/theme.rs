//! The colours of the glass window. Behind it can be anything, so every text is checked against
//! the worst there is: pure white behind dark glass, and pure black behind light glass.
use crate::appearance::{Accent, Look, Tone};
use smooth_shapes::color::{rgb, Color, Palette};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub look: Look,
    /// Laid over the blurred picture of what is behind the window.
    pub tint: Color,
    /// Without transparency effects.
    pub solid: Color,
    /// The bar's islands and the pill.
    pub island: Color,
    /// A card on the window, a box on the pill or in a card, and the selected one of several.
    pub card: Color,
    pub well: Color,
    pub raised: Color,
    /// A button, and the page the bar is on. White on white can't be seen, so light glass uses grey.
    pub button: Color,
    pub hover: Color,
    pub line: Color,
    pub rim: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
}

impl Theme {
    pub fn new(look: Look) -> Theme {
        let (w, b) = (Color::WHITE, Color::BLACK);
        // Lighter than on the solid window, because glass over something bright is lighter as well.
        let accent = match (look.accent, look.dark) {
            (Accent::Blue, true) => rgb(0x9CC6F8),
            (Accent::Blue, false) => rgb(0x14549B),
            (Accent::Purple, true) => rgb(0xCBB4FF),
            (Accent::Purple, false) => rgb(0x6838AC),
            (Accent::Rose, true) => rgb(0xF9B4CE),
            (Accent::Rose, false) => rgb(0x9A2856),
            (Accent::Green, true) => rgb(0x5CE0A9),
            (Accent::Green, false) => rgb(0x12633D),
        };
        if look.dark {
            Theme { look, tint: rgb(0x0D0F15).alpha(0.86), solid: rgb(0x14161D), island: rgb(0x08090D).alpha(0.88), card: w.alpha(0.06), well: w.alpha(0.07),
                raised: w.alpha(0.13), button: w.alpha(0.13), hover: w.alpha(0.05), line: w.alpha(0.09), rim: w.alpha(0.18), text: rgb(0xF4F5F8), muted: rgb(0xC6CAD3), accent }
        } else {
            Theme { look, tint: rgb(0xF3F4F8).alpha(0.88), solid: rgb(0xEFF0F5), island: rgb(0xFFFFFF).alpha(0.88), card: w.alpha(0.55), well: b.alpha(0.05),
                raised: w.alpha(0.90), button: b.alpha(0.07), hover: b.alpha(0.04), line: b.alpha(0.09), rim: b.alpha(0.12), text: rgb(0x16181D), muted: rgb(0x454B56), accent }
        }
    }

    pub fn tone(&self, tone: Tone) -> Color {
        match (tone, self.look.dark) {
            (Tone::Good, true) => rgb(0x5CE0A9), (Tone::Good, false) => rgb(0x12633D),
            (Tone::Warn, true) => rgb(0xF0C878), (Tone::Warn, false) => rgb(0x744B00),
            (Tone::Bad, true) => rgb(0xFFB0B0), (Tone::Bad, false) => rgb(0xA32530),
            (Tone::Quiet, _) => self.muted,
            (Tone::Text, _) => self.text,
        }
    }

    pub fn on_accent(&self) -> Color { if self.look.dark { rgb(0x0B0D12) } else { Color::WHITE } }

    /// What Smooth's glass needs to know, for the islands.
    pub fn glass(&self) -> Palette {
        Palette { dark: self.look.dark, text: self.text, dim: self.muted, faint: self.muted, card: self.card, track: self.well, well: self.well, raised: self.raised,
            glow: self.hover, line: self.line, accent: self.accent, on_accent: self.on_accent(), tint: (self.island, self.island), solid: self.island.alpha(1.0), rim: self.rim,
            good: self.tone(Tone::Good), warn: self.tone(Tone::Warn), bad: self.tone(Tone::Bad) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn over(top: Color, under: Color) -> Color { under.mix(top.alpha(1.0), top.a) }

    #[test]
    fn text_is_readable_whatever_is_behind_the_window() {
        for dark in [true, false] {
            for accent in Accent::ALL {
                let t = Theme::new(Look { dark, accent });
                let worst = if dark { Color::WHITE } else { Color::BLACK };
                let (window, island) = (over(t.tint, worst), over(t.island, worst));
                let mut places = Vec::new();
                for (name, under) in [("window", window), ("solid window", t.solid), ("island", island), ("solid island", t.island.alpha(1.0))] {
                    places.push((name.to_string(), under));
                    for (on, layer) in [("card", t.card), ("well", t.well), ("raised", t.raised), ("button", t.button)] { places.push((format!("{on} on {name}"), over(layer, under))) }
                    places.push((format!("hovered card on {name}"), over(t.hover, over(t.card, under))));
                }
                for (place, under) in places {
                    for (what, color) in [("text", t.text), ("muted", t.muted), ("accent", t.accent), ("good", t.tone(Tone::Good)), ("warn", t.tone(Tone::Warn)), ("bad", t.tone(Tone::Bad))] {
                        let c = color.contrast(under);
                        assert!(c >= 4.5, "{what} on {place}, {:?}: {c:.2}", t.look);
                    }
                }
                assert!(t.on_accent().contrast(t.accent) >= 4.5);
            }
        }
    }
}
