//! Light or dark, the accent colour, and every colour the windows use in each.
//! Also the text sizes, spacing and rounding they share, in logical pixels.
//! The in-game overlay isn't part of this: it stays black, to be readable over any game.
//! Pure logic tests run on any OS: rustc --edition 2021 --test app/src/appearance.rs -o /tmp/appearance && /tmp/appearance

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Theme { #[default] System, Dark, Light }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Accent { #[default] Green, Blue, Purple, Rose }

impl Theme {
    /// In the order Settings lists them.
    pub const ALL: [Theme; 3] = [Theme::System, Theme::Dark, Theme::Light];
    /// As in push.ini.
    pub fn name(self) -> &'static str { match self { Theme::System => "system", Theme::Dark => "dark", Theme::Light => "light" } }
    pub fn parse(text: &str) -> Self { Self::ALL.into_iter().find(|t| t.name() == text).unwrap_or_default() }
}

impl Accent {
    pub const ALL: [Accent; 4] = [Accent::Green, Accent::Blue, Accent::Purple, Accent::Rose];
    pub fn name(self) -> &'static str { match self { Accent::Green => "green", Accent::Blue => "blue", Accent::Purple => "purple", Accent::Rose => "rose" } }
    pub fn parse(text: &str) -> Self { Self::ALL.into_iter().find(|a| a.name() == text).unwrap_or_default() }
}

/// What a colour says. It means the same in every theme and accent.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tone { Good, Warn, Bad, #[default] Quiet, Text }

/// What the windows look like now, with Follow Windows already settled.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Look { pub dark: bool, pub accent: Accent }

impl Look {
    pub fn new(theme: Theme, accent: Accent, system_dark: impl FnOnce() -> bool) -> Self {
        Look { dark: match theme { Theme::System => system_dark(), Theme::Dark => true, Theme::Light => false }, accent }
    }

    pub fn tone(self, tone: Tone) -> u32 {
        match (tone, self.dark) {
            (Tone::Good, true) => 0x43D69A, (Tone::Good, false) => 0x167448,
            (Tone::Warn, true) => 0xE5B75A, (Tone::Warn, false) => 0x8A5A00,
            (Tone::Bad, true) => 0xF07575, (Tone::Bad, false) => 0xBB303B,
            (Tone::Quiet, true) => 0x969CA8, (Tone::Quiet, false) => 0x5F6B7C,
            (Tone::Text, true) => 0xF0F2F5, (Tone::Text, false) => 0x1B1F24,
        }
    }

    /// Smaller text that explains.
    pub fn muted(self) -> u32 { if self.dark { 0xA5ABB4 } else { 0x56606D } }

    pub fn accent(self) -> u32 {
        match (self.accent, self.dark) {
            (Accent::Green, true) => 0x43D69A, (Accent::Green, false) => 0x167448,
            (Accent::Blue, true) => 0x8CBCF5, (Accent::Blue, false) => 0x165EAC,
            (Accent::Purple, true) => 0xC2A7FF, (Accent::Purple, false) => 0x7040B5,
            (Accent::Rose, true) => 0xF6A4C3, (Accent::Rose, false) => 0xA72E60,
        }
    }

    /// Lightly tinted selection or status surface.
    pub fn tint(self, color: u32) -> u32 {
        let weight = if self.dark { 13 } else { 8 };
        let channel = |shift: u32| (((self.window() >> shift & 255) * (100 - weight) + (color >> shift & 255) * weight) / 100) << shift;
        channel(16) | channel(8) | channel(0)
    }

    /// On a button of the accent colour.
    pub fn on_accent(self) -> u32 { if self.dark { 0x000000 } else { 0xFFFFFF } }

    /// Behind everything: the window, the sidebar beside the pages, a card, and something raised on a card.
    pub fn window(self) -> u32 { if self.dark { 0x121518 } else { 0xF3F4F6 } }
    pub fn sidebar(self) -> u32 { if self.dark { 0x191D21 } else { 0xEBEDF0 } }
    pub fn card(self) -> u32 { if self.dark { 0x1D2227 } else { 0xFFFFFF } }
    pub fn raised(self) -> u32 { if self.dark { 0x2B3033 } else { 0xF4F5F7 } }
    /// The quiet outline of cards, and the lines between rows.
    pub fn line(self) -> u32 { if self.dark { 0x30383F } else { 0xDCE0E5 } }
    /// A warning card: amber, mostly see-through, over a card.
    pub fn notice(self) -> (u32, u8) { (0xE8B23B, if self.dark { 0x24 } else { 0x2E }) }
}

// ---------- text sizes ----------

/// Labels, table headings and notes. Nothing is smaller.
pub const TEXT_CAPTION: u32 = 12;
/// Supporting text and table values.
pub const TEXT_SMALL: u32 = 13;
/// Body text, controls and navigation.
pub const TEXT_BODY: u32 = 14;
/// The heading of a chart, or of part of a card.
pub const TEXT_LEAD: u32 = 15;
/// A game's name on its card.
pub const TEXT_NAME: u32 = 16;
pub const TEXT_SECTION: u32 = 17;
/// A question or a larger section.
pub const TEXT_PROMPT: u32 = 18;
/// What the video archive is doing.
pub const TEXT_STATUS: u32 = 20;
/// The game last played.
pub const TEXT_SESSION: u32 = 21;
/// Readings: the average on a game's card, temperatures and scores, totals, and the main ones.
pub const TEXT_FIGURE_GAME: u32 = 22;
pub const TEXT_FIGURE_SMALL: u32 = 23;
pub const TEXT_FIGURE: u32 = 24;
pub const TEXT_FIGURE_LARGE: u32 = 32;
/// A page's title, and the game being played.
pub const TEXT_TITLE: u32 = 28;

// ---------- spacing ----------

/// Between things side by side or one above the other, named after what each mostly separates.
pub const GAP_HAIRLINE: u32 = 1;
pub const GAP_LINES: u32 = 2;
pub const GAP_FIGURE: u32 = 3;
pub const GAP_LABEL: u32 = 4;
pub const GAP_ICON: u32 = 6;
pub const GAP_RESULTS: u32 = 7;
pub const GAP_CONTROLS: u32 = 8;
pub const GAP_ROW: u32 = 10;
pub const GAP_CARDS: u32 = 12;
pub const GAP_SECTIONS: u32 = 14;
pub const GAP_COLUMNS: u32 = 16;
pub const GAP_PAGE: u32 = 18;
pub const GAP_WIDE: u32 = 20;

/// Space inside something: left, top, right, bottom. Written the way the layouts take it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pad(pub u32, pub u32, pub u32, pub u32);

impl std::fmt::Display for Pad {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "{},{},{},{}", self.0, self.1, self.2, self.3) }
}

/// Around a page: Overview and Activity, those with settings, and Tuning.
pub const PAD_PAGE: Pad = Pad(28, 22, 28, 24);
pub const PAD_FORM_PAGE: Pad = Pad(28, 24, 28, 28);
pub const PAD_TUNING_PAGE: Pad = Pad(26, 20, 26, 24);
pub const PAD_SIDEBAR: Pad = Pad(10, 16, 10, 14);
pub const PAD_STATUS_BAR: Pad = Pad(24, 10, 16, 10);
/// The bars under a page: unsaved changes, and a message.
pub const PAD_DRAFT: Pad = Pad(24, 10, 24, 10);
pub const PAD_MESSAGE: Pad = Pad(28, 10, 28, 10);
/// Most cards, warnings and settings rows.
pub const PAD_CARD: Pad = Pad(16, 12, 16, 12);
pub const PAD_TUNING_CARD: Pad = Pad(16, 14, 16, 14);
pub const PAD_GAME: Pad = Pad(12, 12, 12, 12);
pub const PAD_STATUS: Pad = Pad(20, 18, 20, 18);
pub const PAD_SESSION: Pad = Pad(22, 18, 22, 18);
/// Setup and empty pages.
pub const PAD_PANEL: Pad = Pad(20, 20, 20, 20);
/// Something raised on a card.
pub const PAD_INSET: Pad = Pad(12, 8, 12, 8);
pub const PAD_EXPANDER: Pad = Pad(8, 8, 8, 8);
pub const PAD_PILL: Pad = Pad(14, 7, 14, 7);

// ---------- rounding ----------

/// The bar beside the selected page.
pub const ROUND_BAR: u32 = 2;
/// A result on a game's card.
pub const ROUND_MARK: u32 = 3;
pub const ROUND_GROUP: u32 = 4;
/// Status dots, which are circles.
pub const ROUND_DOT_SMALL: u32 = 4;
pub const ROUND_DOT: u32 = 5;
/// Artwork, and something raised on a card.
pub const ROUND_TILE: u32 = 6;
pub const ROUND_CARD: u32 = 8;
/// A page's main card.
pub const ROUND_PANEL: u32 = 12;
/// Status badges, with round ends.
pub const ROUND_PILL: u32 = 18;

/// Whether Windows is set to dark for apps. Windows itself counts a missing setting as light.
#[cfg(windows)]
pub fn system_dark() -> bool {
    use windows_sys::Win32::System::Registry::*;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), wide("AppsUseLightTheme"));
    let (mut light, mut size) = (1u32, 4u32);
    let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut light as *mut u32 as *mut _, &mut size) };
    result == 0 && light == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    fn looks() -> impl Iterator<Item = Look> { [true, false].into_iter().flat_map(|dark| Accent::ALL.map(|accent| Look { dark, accent })) }
    fn channels(c: u32) -> [f64; 3] { [16, 8, 0].map(|s| (c >> s & 255) as f64) }
    fn over((top, alpha): (u32, u8), under: u32) -> u32 {
        let (t, u, a) = (channels(top), channels(under), alpha as f64 / 255.0);
        let [r, g, b] = [0, 1, 2].map(|i| (t[i] * a + u[i] * (1.0 - a)).round() as u32);
        r << 16 | g << 8 | b
    }
    /// As WCAG measures it.
    fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
        let light = |c: [f64; 3]| {
            let [r, g, b] = c.map(|v| { let v = v / 255.0; if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }
    #[test]
    fn names_survive_and_anything_else_is_the_default() {
        for t in Theme::ALL { assert_eq!(Theme::parse(t.name()), t) }
        for a in Accent::ALL { assert_eq!(Accent::parse(a.name()), a) }
        assert_eq!((Theme::parse("sepia"), Accent::parse("")), (Theme::System, Accent::Green));
    }
    #[test]
    fn only_follow_windows_asks_windows() {
        let dark = |theme, system: bool| Look::new(theme, Accent::Green, || system).dark;
        assert_eq!((dark(Theme::System, true), dark(Theme::System, false)), (true, false));
        assert_eq!((dark(Theme::Dark, false), dark(Theme::Light, true)), (true, false));
        Look::new(Theme::Light, Accent::Green, || panic!("not needed"));
    }
    #[test]
    fn text_is_readable_on_everything_it_is_on() {
        for look in looks() {
            for (name, behind) in [("window", look.window()), ("sidebar", look.sidebar()), ("card", look.card()), ("raised", look.raised()), ("notice", over(look.notice(), look.card()))] {
                let behind = channels(behind);
                let mut on = vec![("text", look.tone(Tone::Text)), ("muted", look.muted())];
                if name != "notice" { on.extend([("warn", look.tone(Tone::Warn)), ("accent", look.accent())]) }
                if name != "notice" { on.extend([("good", look.tone(Tone::Good)), ("bad", look.tone(Tone::Bad)), ("quiet", look.tone(Tone::Quiet))]) }
                for (what, color) in on {
                    let c = contrast(channels(color), behind);
                    assert!(c >= 4.5, "{what} on {name}, {look:?}: {c:.2}");
                }
            }
            for tone in [Tone::Good, Tone::Warn, Tone::Bad] {
                let color = look.tone(tone);
                let ratio = contrast(channels(color), channels(look.tint(color)));
                assert!(ratio >= 4.5, "{tone:?} badge, {look:?}: {ratio:.2}");
            }
            assert!(contrast(channels(look.on_accent()), channels(look.accent())) >= 4.5, "button, {look:?}");
        }
    }
}
