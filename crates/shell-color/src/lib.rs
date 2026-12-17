//! Parsing for terminal color

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SuggestionColor {
    pub fg: Option<VTermColor>,
    pub bg: Option<VTermColor>,
}

impl SuggestionColor {
    pub fn fg(&self) -> Option<VTermColor> {
        self.fg.clone()
    }

    pub fn bg(&self) -> Option<VTermColor> {
        self.bg.clone()
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum VTermColor {
    Rgb { red: u8, green: u8, blue: u8 },
    Indexed { idx: u8 },
}

impl VTermColor {
    const fn from_idx(idx: u8) -> Self {
        VTermColor::Indexed { idx }
    }

    const fn from_rgb(red: u8, green: u8, blue: u8) -> Self {
        VTermColor::Rgb { red, green, blue }
    }
}

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct ColorSupport: u32 {
        const TERM256 = 1 << 1;
        const TERM24BIT = 1 << 2;
    }
}

/// Detects term256 and term24bit support from the process environment.
pub fn get_color_support() -> ColorSupport {
    color_support_from(|key| std::env::var(key).ok())
}

fn color_support_from(var: impl Fn(&str) -> Option<String>) -> ColorSupport {
    let term = var("TERM");
    let term = term.as_deref();

    let support_term256 = match term {
        Some(term) if term.contains("256color") => true,
        Some(term) if term.contains("xterm") => {
            // Terminal.app before version 300 cannot handle 256 colours.
            if var("TERM_PROGRAM").as_deref() == Some("Apple_Terminal") {
                version_number(var("TERM_PROGRAM_VERSION")) > 299
            } else {
                true
            }
        },
        _ => false,
    };

    // Screen and emacs' ansi-term swallow truecolor sequences.
    let support_term24bit = if var("STY").is_some() || term.is_some_and(|term| term.starts_with("eterm")) {
        false
    } else if let Some(colorterm) = var("COLORTERM") {
        colorterm == "truecolor" || colorterm == "24bit"
    } else if var("KONSOLE_VERSION").is_some() || var("KONSOLE_PROFILE_NAME").is_some() {
        true
    } else if let Some(session_id) = var("ITERM_SESSION_ID") {
        // Only iTerm versions with truecolor put a colon in the session id.
        session_id.contains(':')
    } else if term.is_some_and(|term| term.starts_with("st-")) {
        true
    } else {
        version_number(var("VTE_VERSION")) > 3600
    };

    let mut support = ColorSupport::empty();
    support.set(ColorSupport::TERM256, support_term256);
    support.set(ColorSupport::TERM24BIT, support_term24bit);
    support
}

fn version_number(value: Option<String>) -> i32 {
    value.and_then(|value| value.parse().ok()).unwrap_or(0)
}

pub fn parse_suggestion_color_zsh_autosuggest(suggestion_str: &str, color_support: ColorSupport) -> SuggestionColor {
    let mut sc = SuggestionColor { fg: None, bg: None };

    for entry in suggestion_str.split(',') {
        let (is_fg, color_name) = match (entry.strip_prefix("fg="), entry.strip_prefix("bg=")) {
            (Some(name), _) => (true, name),
            (None, Some(name)) => (false, name),
            (None, None) => continue,
        };

        let rgb = if color_name.starts_with('#') {
            try_parse_rgb(color_name)
        } else {
            None
        };

        let color = if let Some(idx) = try_parse_named(color_name) {
            Some(VTermColor::from_idx(idx))
        } else if let Some(rgb) = rgb {
            Some(rgb_to_vterm_color(rgb, color_support))
        } else {
            // Unparsable input reads as index 0; kept for compatibility.
            let index = color_name.parse::<u64>().unwrap_or(0);
            let limit = if color_support.is_empty() { 16 } else { 256 };
            (index < limit).then_some(VTermColor::from_idx(index as u8))
        };

        if let Some(color) = color {
            if is_fg {
                sc.fg = Some(color);
            } else {
                sc.bg = Some(color);
            }
        }
    }

    sc
}

const fn squared_difference(p1: i64, p2: i64) -> u64 {
    let diff = (p1 - p2).unsigned_abs();
    diff * diff
}

const fn convert_color(rgb: [u8; 3], colors: &[u32]) -> u8 {
    let r = rgb[0] as i64;
    let g = rgb[1] as i64;
    let b = rgb[2] as i64;

    let mut best_distance = u64::MAX;
    let mut best_index = u8::MAX;

    let mut i = 0;
    while i < colors.len() {
        let color = colors[i];
        let test_r = ((color >> 16) & 0xff) as i64;
        let test_g = ((color >> 8) & 0xff) as i64;
        let test_b = (color & 0xff) as i64;
        let distance = squared_difference(r, test_r) + squared_difference(g, test_g) + squared_difference(b, test_b);
        if distance <= best_distance {
            best_index = i as u8;
            best_distance = distance;
        }
        i += 1;
    }

    best_index
}

/// We support the following style of rgb formats (case insensitive):
/// `#FA3`, `#F3A035`, `FA3`, `F3A035`
fn try_parse_rgb(name: &str) -> Option<[u8; 3]> {
    let name = name.strip_prefix('#').unwrap_or(name).as_bytes();
    let mut rgb = [0; 3];

    match name.len() {
        3 => {
            for (channel, c) in rgb.iter_mut().zip(name) {
                let val = char::from(*c).to_digit(16)? as u8;
                *channel = val * 16 + val;
            }
        },
        6 => {
            for (channel, pair) in rgb.iter_mut().zip(name.chunks_exact(2)) {
                let val_hi = char::from(pair[0]).to_digit(16)? as u8;
                let val_low = char::from(pair[1]).to_digit(16)? as u8;
                *channel = val_hi * 16 + val_low;
            }
        },
        _ => return None,
    }

    Some(rgb)
}

// Keep this sorted alphabetically: lookups use binary search.
static NAMED_COLORS: &[(&str, u8)] = &[
    ("black", 0),
    ("blue", 4),
    ("brblack", 8),
    ("brblue", 12),
    ("brbrown", 11),
    ("brcyan", 14),
    ("brgreen", 10),
    ("brgrey", 8),
    ("brmagenta", 13),
    ("brown", 3),
    ("brpurple", 13),
    ("brred", 9),
    ("brwhite", 15),
    ("bryellow", 11),
    ("cyan", 6),
    ("green", 2),
    ("grey", 7),
    ("magenta", 5),
    ("purple", 5),
    ("red", 1),
    ("white", 7),
    ("yellow", 3),
];

fn try_parse_named(name: &str) -> Option<u8> {
    let name = name.to_ascii_lowercase();
    NAMED_COLORS
        .binary_search_by(|&(entry, _)| entry.cmp(name.as_str()))
        .ok()
        .map(|i| NAMED_COLORS[i].1)
}

const fn term16_color_for_rgb(rgb: [u8; 3]) -> u8 {
    const K_COLORS: &[u32] = &[
        0x000000, // Black
        0x800000, // Red
        0x008000, // Green
        0x808000, // Yellow
        0x000080, // Blue
        0x800080, // Magenta
        0x008080, // Cyan
        0xc0c0c0, // White
        0x808080, // Bright Black
        0xff0000, // Bright Red
        0x00ff00, // Bright Green
        0xffff00, // Bright Yellow
        0x0000ff, // Bright Blue
        0xff00ff, // Bright Magenta
        0x00ffff, // Bright Cyan
        0xffffff, // Bright White
    ];
    convert_color(rgb, K_COLORS)
}

const fn term256_color_for_rgb(rgb: [u8; 3]) -> u8 {
    const K_COLORS: &[u32] = &[
        0x000000, 0x00005f, 0x000087, 0x0000af, 0x0000d7, 0x0000ff, 0x005f00, 0x005f5f, 0x005f87, 0x005faf, 0x005fd7,
        0x005fff, 0x008700, 0x00875f, 0x008787, 0x0087af, 0x0087d7, 0x0087ff, 0x00af00, 0x00af5f, 0x00af87, 0x00afaf,
        0x00afd7, 0x00afff, 0x00d700, 0x00d75f, 0x00d787, 0x00d7af, 0x00d7d7, 0x00d7ff, 0x00ff00, 0x00ff5f, 0x00ff87,
        0x00ffaf, 0x00ffd7, 0x00ffff, 0x5f0000, 0x5f005f, 0x5f0087, 0x5f00af, 0x5f00d7, 0x5f00ff, 0x5f5f00, 0x5f5f5f,
        0x5f5f87, 0x5f5faf, 0x5f5fd7, 0x5f5fff, 0x5f8700, 0x5f875f, 0x5f8787, 0x5f87af, 0x5f87d7, 0x5f87ff, 0x5faf00,
        0x5faf5f, 0x5faf87, 0x5fafaf, 0x5fafd7, 0x5fafff, 0x5fd700, 0x5fd75f, 0x5fd787, 0x5fd7af, 0x5fd7d7, 0x5fd7ff,
        0x5fff00, 0x5fff5f, 0x5fff87, 0x5fffaf, 0x5fffd7, 0x5fffff, 0x870000, 0x87005f, 0x870087, 0x8700af, 0x8700d7,
        0x8700ff, 0x875f00, 0x875f5f, 0x875f87, 0x875faf, 0x875fd7, 0x875fff, 0x878700, 0x87875f, 0x878787, 0x8787af,
        0x8787d7, 0x8787ff, 0x87af00, 0x87af5f, 0x87af87, 0x87afaf, 0x87afd7, 0x87afff, 0x87d700, 0x87d75f, 0x87d787,
        0x87d7af, 0x87d7d7, 0x87d7ff, 0x87ff00, 0x87ff5f, 0x87ff87, 0x87ffaf, 0x87ffd7, 0x87ffff, 0xaf0000, 0xaf005f,
        0xaf0087, 0xaf00af, 0xaf00d7, 0xaf00ff, 0xaf5f00, 0xaf5f5f, 0xaf5f87, 0xaf5faf, 0xaf5fd7, 0xaf5fff, 0xaf8700,
        0xaf875f, 0xaf8787, 0xaf87af, 0xaf87d7, 0xaf87ff, 0xafaf00, 0xafaf5f, 0xafaf87, 0xafafaf, 0xafafd7, 0xafafff,
        0xafd700, 0xafd75f, 0xafd787, 0xafd7af, 0xafd7d7, 0xafd7ff, 0xafff00, 0xafff5f, 0xafff87, 0xafffaf, 0xafffd7,
        0xafffff, 0xd70000, 0xd7005f, 0xd70087, 0xd700af, 0xd700d7, 0xd700ff, 0xd75f00, 0xd75f5f, 0xd75f87, 0xd75faf,
        0xd75fd7, 0xd75fff, 0xd78700, 0xd7875f, 0xd78787, 0xd787af, 0xd787d7, 0xd787ff, 0xd7af00, 0xd7af5f, 0xd7af87,
        0xd7afaf, 0xd7afd7, 0xd7afff, 0xd7d700, 0xd7d75f, 0xd7d787, 0xd7d7af, 0xd7d7d7, 0xd7d7ff, 0xd7ff00, 0xd7ff5f,
        0xd7ff87, 0xd7ffaf, 0xd7ffd7, 0xd7ffff, 0xff0000, 0xff005f, 0xff0087, 0xff00af, 0xff00d7, 0xff00ff, 0xff5f00,
        0xff5f5f, 0xff5f87, 0xff5faf, 0xff5fd7, 0xff5fff, 0xff8700, 0xff875f, 0xff8787, 0xff87af, 0xff87d7, 0xff87ff,
        0xffaf00, 0xffaf5f, 0xffaf87, 0xffafaf, 0xffafd7, 0xffafff, 0xffd700, 0xffd75f, 0xffd787, 0xffd7af, 0xffd7d7,
        0xffd7ff, 0xffff00, 0xffff5f, 0xffff87, 0xffffaf, 0xffffd7, 0xffffff, 0x080808, 0x121212, 0x1c1c1c, 0x262626,
        0x303030, 0x3a3a3a, 0x444444, 0x4e4e4e, 0x585858, 0x626262, 0x6c6c6c, 0x767676, 0x808080, 0x8a8a8a, 0x949494,
        0x9e9e9e, 0xa8a8a8, 0xb2b2b2, 0xbcbcbc, 0xc6c6c6, 0xd0d0d0, 0xdadada, 0xe4e4e4, 0xeeeeee,
    ];
    16 + convert_color(rgb, K_COLORS)
}

fn rgb_to_vterm_color(rgb: [u8; 3], color_support: ColorSupport) -> VTermColor {
    if color_support.contains(ColorSupport::TERM24BIT) {
        VTermColor::from_rgb(rgb[0], rgb[1], rgb[2])
    } else if color_support.contains(ColorSupport::TERM256) {
        VTermColor::from_idx(term256_color_for_rgb(rgb))
    } else {
        VTermColor::from_idx(term16_color_for_rgb(rgb))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn support(vars: &[(&str, &str)]) -> ColorSupport {
        color_support_from(|key| vars.iter().find(|&&(k, _)| k == key).map(|&(_, v)| v.to_owned()))
    }

    fn zsh(suggestion: &str, color_support: ColorSupport) -> (Option<VTermColor>, Option<VTermColor>) {
        let sc = parse_suggestion_color_zsh_autosuggest(suggestion, color_support);
        (sc.fg, sc.bg)
    }

    fn idx(idx: u8) -> Option<VTermColor> {
        Some(VTermColor::from_idx(idx))
    }

    #[test]
    fn get_color_support_does_not_panic() {
        get_color_support();
    }

    #[test]
    fn color_support() {
        assert_eq!(support(&[]), ColorSupport::empty());

        assert_eq!(support(&[("TERM", "foo_256color_bar")]), ColorSupport::TERM256);
        assert_eq!(support(&[("TERM", "xterm")]), ColorSupport::TERM256);

        assert_eq!(support(&[("TERM", "eterm"), ("STY", "foo")]), ColorSupport::empty());
        assert_eq!(support(&[("COLORTERM", "truecolor")]), ColorSupport::TERM24BIT);
        assert_eq!(support(&[("COLORTERM", "24bit")]), ColorSupport::TERM24BIT);
        assert_eq!(support(&[("COLORTERM", "foo")]), ColorSupport::empty());
        assert_eq!(support(&[("KONSOLE_VERSION", "foo")]), ColorSupport::TERM24BIT);
        assert_eq!(support(&[("KONSOLE_PROFILE_NAME", "foo")]), ColorSupport::TERM24BIT);
        assert_eq!(support(&[("ITERM_SESSION_ID", "1:2")]), ColorSupport::TERM24BIT);
        assert_eq!(support(&[("ITERM_SESSION_ID", "12")]), ColorSupport::empty());
        assert_eq!(support(&[("TERM", "st-foo")]), ColorSupport::TERM24BIT);
        assert_eq!(
            support(&[("TERM", "st-256color")]),
            ColorSupport::TERM256 | ColorSupport::TERM24BIT
        );
        assert_eq!(support(&[("VTE_VERSION", "3500")]), ColorSupport::empty());
        assert_eq!(support(&[("VTE_VERSION", "3700")]), ColorSupport::TERM24BIT);
    }

    #[test]
    fn apple_terminal_versions() {
        let apple = |version: Option<&str>| {
            let mut vars = vec![("TERM", "xterm"), ("TERM_PROGRAM", "Apple_Terminal")];
            vars.extend(version.map(|v| ("TERM_PROGRAM_VERSION", v)));
            support(&vars)
        };
        assert_eq!(apple(Some("200")), ColorSupport::empty());
        assert_eq!(apple(Some("299")), ColorSupport::empty());
        assert_eq!(apple(Some("300")), ColorSupport::TERM256);
        assert_eq!(apple(Some("301")), ColorSupport::TERM256);
        assert_eq!(apple(Some("abc")), ColorSupport::empty());
        assert_eq!(apple(None), ColorSupport::empty());

        assert_eq!(
            support(&[
                ("TERM", "xterm-256color"),
                ("TERM_PROGRAM", "Apple_Terminal"),
                ("TERM_PROGRAM_VERSION", "200"),
            ]),
            ColorSupport::TERM256
        );
        assert_eq!(
            support(&[("TERM", "xterm"), ("TERM_PROGRAM", "iTerm.app")]),
            ColorSupport::TERM256
        );
    }

    #[test]
    fn color_support_precedence() {
        assert_eq!(
            support(&[("STY", "foo"), ("COLORTERM", "truecolor")]),
            ColorSupport::empty()
        );
        assert_eq!(
            support(&[("STY", ""), ("COLORTERM", "truecolor")]),
            ColorSupport::empty()
        );
        assert_eq!(
            support(&[("TERM", "eterm-color"), ("COLORTERM", "truecolor")]),
            ColorSupport::empty()
        );

        assert_eq!(
            support(&[("COLORTERM", "foo"), ("KONSOLE_VERSION", "1")]),
            ColorSupport::empty()
        );
        assert_eq!(
            support(&[("COLORTERM", "foo"), ("KONSOLE_PROFILE_NAME", "foo")]),
            ColorSupport::empty()
        );
        assert_eq!(
            support(&[("COLORTERM", "foo"), ("ITERM_SESSION_ID", "1:2")]),
            ColorSupport::empty()
        );
        assert_eq!(
            support(&[("COLORTERM", "foo"), ("VTE_VERSION", "7000")]),
            ColorSupport::empty()
        );
        assert_eq!(
            support(&[("COLORTERM", "foo"), ("TERM", "st-256color")]),
            ColorSupport::TERM256
        );
    }

    #[test]
    fn named_colors_sorted() {
        assert!(NAMED_COLORS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn parse_color() {
        assert!(try_parse_rgb("#ffffff").is_some());
        assert!(try_parse_rgb("#000000").is_some());
        assert!(try_parse_rgb("#ababab").is_some());
        assert!(try_parse_rgb("000000").is_some());
        assert!(try_parse_rgb("ffffff").is_some());
        assert!(try_parse_rgb("abcabc").is_some());
        assert!(try_parse_rgb("#fff").is_some());
        assert!(try_parse_rgb("abc").is_some());
        assert!(try_parse_rgb("123").is_some());
        assert!(try_parse_rgb("fff").is_some());
        assert!(try_parse_rgb("000").is_some());
        assert_eq!(try_parse_rgb("#123"), Some([0x11, 0x22, 0x33]));
        assert_eq!(try_parse_rgb("#F3a035"), Some([0xf3, 0xa0, 0x35]));

        assert!(try_parse_rgb("#xyz").is_none());
        assert!(try_parse_rgb("12").is_none());
        assert!(try_parse_rgb("abcdeh").is_none());
        assert!(try_parse_rgb("#ffff").is_none());
        assert!(try_parse_rgb("12345").is_none());
        assert!(try_parse_rgb("1234567").is_none());

        assert!(try_parse_named("blue").is_some());
        assert!(try_parse_named("white").is_some());
        assert!(try_parse_named("yellow").is_some());
        assert!(try_parse_named("brblack").is_some());
        assert_eq!(try_parse_named("BrBlue"), Some(12));
        assert_eq!(try_parse_named("bRYelLow"), Some(11));

        assert!(try_parse_named("aaa").is_none());
        assert!(try_parse_named("blu").is_none());
        assert!(try_parse_named("other").is_none());
    }

    #[test]
    fn parse_zsh_autosuggest() {
        assert_eq!(
            zsh("fg=#123,bg=#456", ColorSupport::TERM24BIT),
            (
                Some(VTermColor::from_rgb(0x11, 0x22, 0x33)),
                Some(VTermColor::from_rgb(0x44, 0x55, 0x66)),
            )
        );
        assert_eq!(zsh("fg=#123,bg=#456", ColorSupport::empty()), (idx(0), idx(8)));
        assert_eq!(zsh("fg=8", ColorSupport::empty()), (idx(8), None));
        assert_eq!(zsh("invalid=!,,=,bg=cyan", ColorSupport::empty()), (None, idx(6)));
    }

    #[test]
    fn zsh_rgb_fallback_256() {
        assert_eq!(zsh("fg=#123", ColorSupport::TERM256), (idx(235), None));
        assert_eq!(zsh("fg=#ff0000", ColorSupport::TERM256), (idx(196), None));
        assert_eq!(zsh("fg=#5f87af", ColorSupport::TERM256), (idx(67), None));
        assert_eq!(zsh("fg=#808080", ColorSupport::TERM256), (idx(244), None));
        assert_eq!(
            zsh("fg=#808080", ColorSupport::TERM256 | ColorSupport::TERM24BIT),
            (Some(VTermColor::from_rgb(0x80, 0x80, 0x80)), None)
        );
    }

    #[test]
    fn zsh_rgb_fallback_16() {
        assert_eq!(zsh("fg=#c0c0c0", ColorSupport::empty()), (idx(7), None));
        assert_eq!(zsh("fg=#e00", ColorSupport::empty()), (idx(9), None));
        assert_eq!(zsh("fg=#008", ColorSupport::empty()), (idx(4), None));
    }

    #[test]
    fn nearest_color_tie_takes_later_entry() {
        assert_eq!(zsh("fg=#400000", ColorSupport::empty()), (idx(1), None));
        assert_eq!(zsh("fg=#040404", ColorSupport::TERM256), (idx(232), None));
    }

    #[test]
    fn zsh_index_limits() {
        assert_eq!(zsh("fg=255", ColorSupport::TERM256), (idx(255), None));
        assert_eq!(zsh("fg=256", ColorSupport::TERM256), (None, None));
        assert_eq!(zsh("fg=15", ColorSupport::empty()), (idx(15), None));
        assert_eq!(zsh("fg=16", ColorSupport::empty()), (None, None));
        assert_eq!(zsh("fg=16", ColorSupport::TERM24BIT), (idx(16), None));
        assert_eq!(zsh("fg=1,fg=999", ColorSupport::empty()), (idx(1), None));
    }

    #[test]
    fn zsh_unparsable_becomes_zero() {
        assert_eq!(zsh("fg=foo", ColorSupport::empty()), (idx(0), None));
        assert_eq!(zsh("fg=foo", ColorSupport::TERM256), (idx(0), None));
        assert_eq!(zsh("fg=#12", ColorSupport::empty()), (idx(0), None));
        assert_eq!(zsh("bg=#ggg", ColorSupport::TERM24BIT), (None, idx(0)));
    }

    #[test]
    fn zsh_named_colors_ignore_case() {
        assert_eq!(zsh("fg=BrBlue,bg=CYAN", ColorSupport::empty()), (idx(12), idx(6)));
        assert_eq!(zsh("fg=Grey", ColorSupport::TERM24BIT), (idx(7), None));
    }
}
