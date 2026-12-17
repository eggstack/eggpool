pub(crate) const DEFAULT_THEME: &str = "Cyber Red";
const MAX_THEME_NAME_BYTES: usize = 128;

pub(crate) const THEME_NAMES: &[&str] = &[
    "default",
    "Booberry",
    "Catppuccin Latte",
    "Catppuccin Macchiato",
    "Catppuccin Mocha",
    "Cyber Red",
    "Cyberpunk",
    "Dark Green",
    "Discord",
    "Discord (80_ Saturation)",
    "Dracula",
    "Ferra Light",
    "Flexor Dark",
    "Gruvbox",
    "Halcyon Dark",
    "IntelliJ Light",
    "Kanagawa",
    "Macaw Dark",
    "Macaw Light",
    "Matrix",
    "Noctis Lilac",
    "Nord",
    "Nostromo Terminal",
    "One Dark",
    "Oxocarbon",
    "Rose Pine",
    "Rose Pine Dawn",
    "Rose Pine Moon",
    "Solarized Dark",
    "Sonokai",
    "Tokyo Night Storm",
    "VESPER",
    "Zenburn",
    "acton",
    "bam",
    "base16-atelier-forest-light",
    "berlin",
    "black but with important highlights",
    "broc",
    "cork",
    "ferra",
    "forest",
    "lisbon",
    "midnight",
    "oslo",
    "plum",
    "portland",
    "sunset",
    "tofino",
    "vanimo",
    "vik",
];

pub(crate) fn selected_theme(configured: &str) -> &str {
    if configured.len() <= MAX_THEME_NAME_BYTES && THEME_NAMES.contains(&configured) {
        configured
    } else {
        DEFAULT_THEME
    }
}

/// WCAG AA for normal text. A status pill is text, so its foreground has to
/// clear this against the surface it sits on — the theme's card background.
pub(crate) const PILL_MINIMUM_CONTRAST: f64 = 4.5;

/// The derivation aims slightly above the floor so that rounding a channel to
/// an integer cannot land a served value below it.
const PILL_CONTRAST_MARGIN: f64 = 0.05;

/// The status-pill roles, ordered from the least prominent (a placeholder) to
/// the most prominent (a state an operator has to act on).
///
/// The order is also the lightness ladder. A theme whose semantic tokens
/// coincide — several bundled themes give `text.success`, `text.warning` and
/// `text.error` the same colour — would otherwise collapse every pill onto
/// one colour, so each role is placed on its own rung of the ladder as well.
const PILL_ROLES: [(&str, f64); 6] = [
    ("neutral", 0.00),
    ("success", 0.18),
    ("info", 0.36),
    ("warning", 0.54),
    ("sparse", 0.72),
    ("error", 0.90),
];

/// The relative luminance of a theme colour (WCAG 2.x).
pub(crate) fn theme_relative_luminance(color: &str) -> Option<f64> {
    let (red, green, blue) = parse_theme_rgb(color)?;
    let channel = |value: f64| {
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * channel(red) + 0.7152 * channel(green) + 0.0722 * channel(blue))
}

/// Scales a colour's channels toward black. The hue and the saturation of the
/// colour survive the scale, which a lightness-only rewrite would not.
fn theme_darken_color(color: &str, factor: f64) -> Option<String> {
    let (red, green, blue) = parse_theme_rgb(color)?;
    let channel = |value: f64| (value * factor * 255.0).round().clamp(0.0, 255.0) as u8;
    Some(format!(
        "#{:02x}{:02x}{:02x}",
        channel(red),
        channel(green),
        channel(blue)
    ))
}

/// Moves a colour's channels toward white.
fn theme_lighten_color(color: &str, amount: f64) -> Option<String> {
    let (red, green, blue) = parse_theme_rgb(color)?;
    let channel = |value: f64| {
        (value * 255.0 + (255.0 - value * 255.0) * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Some(format!(
        "#{:02x}{:02x}{:02x}",
        channel(red),
        channel(green),
        channel(blue)
    ))
}

/// The foreground for one status-pill role.
///
/// The base is the theme's own semantic colour. It is moved to a lightness
/// that clears `PILL_MINIMUM_CONTRAST` against the theme's card background —
/// the surface the pill text actually sits on — and then placed on the role's
/// rung of the lightness ladder so two roles never collapse onto one colour.
pub(crate) fn theme_pill_color(base: &str, card_background: &str, ladder: f64) -> Option<String> {
    let card_luminance = theme_relative_luminance(card_background)?;
    let floor = PILL_MINIMUM_CONTRAST + PILL_CONTRAST_MARGIN;
    // A light card needs a dark pill and a dark card needs a light one; the
    // luminance bounds below are the two ends of the band that clears the
    // floor on that side.
    let target = if card_luminance >= 0.175 {
        let edge = (card_luminance + 0.05) / floor - 0.05;
        (edge * (1.0 - ladder)).max(0.0)
    } else {
        let low = floor * (card_luminance + 0.05) - 0.05;
        (low + (1.0 - low) * ladder).min(1.0)
    };
    let base_luminance = theme_relative_luminance(base)?;
    if target < base_luminance {
        // Darken until the luminance reaches the target. Darkening only ever
        // increases the contrast against a light card.
        let mut low = 0.0_f64;
        let mut high = 1.0_f64;
        for _ in 0..48 {
            let mid = (low + high) / 2.0;
            let candidate = theme_darken_color(base, mid)?;
            if theme_relative_luminance(&candidate)? > target {
                high = mid;
            } else {
                low = mid;
            }
        }
        theme_darken_color(base, high)
    } else {
        // Lighten until the luminance reaches the target. Lightening only ever
        // increases the contrast against a dark card.
        let mut low = 0.0_f64;
        let mut high = 1.0_f64;
        for _ in 0..48 {
            let mid = (low + high) / 2.0;
            let candidate = theme_lighten_color(base, mid)?;
            if theme_relative_luminance(&candidate)? < target {
                low = mid;
            } else {
                high = mid;
            }
        }
        theme_lighten_color(base, high)
    }
}

pub(crate) fn parse_theme_rgb(color: &str) -> Option<(f64, f64, f64)> {
    let color = color.strip_prefix('#')?;
    if !color.is_ascii() {
        return None;
    }
    let color = if color.len() == 8 {
        color.get(..6)?
    } else if color.len() == 6 {
        color
    } else {
        return None;
    };
    Some((
        u8::from_str_radix(color.get(0..2)?, 16).ok()? as f64 / 255.0,
        u8::from_str_radix(color.get(2..4)?, 16).ok()? as f64 / 255.0,
        u8::from_str_radix(color.get(4..6)?, 16).ok()? as f64 / 255.0,
    ))
}

pub(crate) fn theme_lightness(color: &str) -> Option<f64> {
    let (red, green, blue) = parse_theme_rgb(color)?;
    Some((red.max(green).max(blue) + red.min(green).min(blue)) / 2.0)
}

pub(crate) fn mix_theme_colors(base: &str, target: &str, ratio: f64) -> Option<String> {
    let channels = |color: &str| -> Option<(i32, i32, i32)> {
        let color = color.strip_prefix('#')?;
        if !color.is_ascii() {
            return None;
        }
        let color = if color.len() == 8 {
            color.get(..6)?
        } else {
            color
        };
        if color.len() != 6 {
            return None;
        }
        Some((
            i32::from_str_radix(color.get(0..2)?, 16).ok()?,
            i32::from_str_radix(color.get(2..4)?, 16).ok()?,
            i32::from_str_radix(color.get(4..6)?, 16).ok()?,
        ))
    };
    let (base_red, base_green, base_blue) = channels(base)?;
    let (target_red, target_green, target_blue) = channels(target)?;
    let channel = |base: i32, target: i32| (base as f64 + (target - base) as f64 * ratio) as u8;
    Some(format!(
        "#{:02x}{:02x}{:02x}",
        channel(base_red, target_red),
        channel(base_green, target_green),
        channel(base_blue, target_blue),
    ))
}

pub(crate) fn adjust_theme_lightness(color: &str, factor: f64) -> Option<String> {
    let (red, green, blue) = parse_theme_rgb(color)?;
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let lightness = (max + min) / 2.0;
    let delta = max - min;
    if delta == 0.0 {
        let channel = (lightness * factor).clamp(0.0, 1.0);
        return Some(format!(
            "#{:02x}{:02x}{:02x}",
            (channel * 255.0) as u8,
            (channel * 255.0) as u8,
            (channel * 255.0) as u8,
        ));
    }

    let saturation = if lightness <= 0.5 {
        delta / (max + min)
    } else {
        delta / (2.0 - max - min)
    };
    let hue = if max == red {
        ((green - blue) / delta + if green < blue { 6.0 } else { 0.0 }) / 6.0
    } else if max == green {
        ((blue - red) / delta + 2.0) / 6.0
    } else {
        ((red - green) / delta + 4.0) / 6.0
    };
    let lightness = (lightness * factor).clamp(0.0, 1.0);
    let q = if lightness < 0.5 {
        lightness * (1.0 + saturation)
    } else {
        lightness + saturation - lightness * saturation
    };
    let p = 2.0 * lightness - q;
    let hue_to_rgb = |mut hue: f64| {
        if hue < 0.0 {
            hue += 1.0;
        } else if hue > 1.0 {
            hue -= 1.0;
        }
        if hue < 1.0 / 6.0 {
            p + (q - p) * 6.0 * hue
        } else if hue < 0.5 {
            q
        } else if hue < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - hue) * 6.0
        } else {
            p
        }
    };
    Some(format!(
        "#{:02x}{:02x}{:02x}",
        (hue_to_rgb(hue + 1.0 / 3.0) * 255.0) as u8,
        (hue_to_rgb(hue) * 255.0) as u8,
        (hue_to_rgb(hue - 1.0 / 3.0) * 255.0) as u8,
    ))
}

pub(crate) fn theme_heatmap_colors(name: &str) -> [String; 5] {
    let Some(bytes) = theme_bytes(name) else {
        return [
            "#ebedf0".to_owned(),
            "#9be9a8".to_owned(),
            "#40c463".to_owned(),
            "#30a14e".to_owned(),
            "#216e39".to_owned(),
        ];
    };
    let value = std::str::from_utf8(bytes)
        .unwrap_or("")
        .parse::<toml::Value>()
        .unwrap_or_else(|_| toml::Value::Table(Default::default()));
    let background = theme_value(&value, &["general", "background"], "#1e1e2e");
    let primary = theme_value(&value, &["text", "primary"], "#cdd6f4");
    let success = theme_value(&value, &["text", "success"], "#a6e3a1");
    let page_background = if parse_theme_rgb(background)
        .is_some_and(|(r, g, b)| (r.max(g).max(b) + r.min(g).min(b)) / 2.0 < 0.5)
    {
        theme_value(&value, &["buffer", "background"], background)
    } else {
        background
    };
    let mix = |base: &str, target: &str, ratio: f64| {
        let (Some((r1, g1, b1)), Some((r2, g2, b2))) =
            (parse_theme_rgb(base), parse_theme_rgb(target))
        else {
            return base.to_owned();
        };
        format!(
            "#{:02x}{:02x}{:02x}",
            (r1 * 255.0 + (r2 - r1) * 255.0 * ratio) as u8,
            (g1 * 255.0 + (g2 - g1) * 255.0 * ratio) as u8,
            (b1 * 255.0 + (b2 - b1) * 255.0 * ratio) as u8,
        )
    };
    let adjust = |color: &str, factor: f64| {
        let Some((r, g, b)) = parse_theme_rgb(color) else {
            return color.to_owned();
        };
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let mut lightness = (max + min) / 2.0;
        let delta = max - min;
        if delta == 0.0 {
            lightness = (lightness * factor).clamp(0.0, 1.0);
            let channel = (lightness * 255.0) as u8;
            return format!("#{channel:02x}{channel:02x}{channel:02x}");
        }
        let saturation = if lightness > 0.5 {
            delta / (2.0 - max - min)
        } else {
            delta / (max + min)
        };
        let hue = if max == r {
            (g - b) / delta + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        } / 6.0;
        lightness = (lightness * factor).clamp(0.0, 1.0);
        let q = if lightness < 0.5 {
            lightness * (1.0 + saturation)
        } else {
            lightness + saturation - lightness * saturation
        };
        let p = 2.0 * lightness - q;
        let hue_channel = |mut t: f64| {
            if t < 0.0 {
                t += 1.0;
            }
            if t > 1.0 {
                t -= 1.0;
            }
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 1.0 / 2.0 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        format!(
            "#{:02x}{:02x}{:02x}",
            (hue_channel(hue + 1.0 / 3.0) * 255.0) as u8,
            (hue_channel(hue) * 255.0) as u8,
            (hue_channel(hue - 1.0 / 3.0) * 255.0) as u8,
        )
    };
    [
        mix(page_background, primary, 0.06),
        mix(page_background, success, 0.35),
        success.to_owned(),
        adjust(success, 0.7),
        adjust(success, 0.45),
    ]
}

pub(crate) fn theme_variables(name: &str) -> String {
    let Some(bytes) = theme_bytes(name) else {
        return String::new();
    };
    let value = std::str::from_utf8(bytes)
        .unwrap_or("")
        .parse::<toml::Value>()
        .unwrap_or_else(|_| toml::Value::Table(Default::default()));
    let get = |path: &[&str], fallback: &'static str| theme_value(&value, path, fallback);
    let general_background = get(&["general", "background"], "#1e1e2e");
    let text_primary = get(&["text", "primary"], "#cdd6f4");
    let text_secondary = get(&["text", "secondary"], "#a6adc8");
    let text_success = get(&["text", "success"], "#a6e3a1");
    let text_error = get(&["text", "error"], "#f38ba8");
    let buffer_background = get(&["buffer", "background"], "#1e1e2e");
    let buffer_title = get(&["buffer", "background_title_bar"], "#181825");
    let buffer_url = get(&["buffer", "url"], "#89b4fa");
    let buffer_action = get(&["buffer", "action"], "#fab387");
    // Page and card surfaces must be opaque. `body` paints its gradient via
    // `background-image` with no `background-color` behind it, and the card
    // fill is what separates a panel from the watermark behind it, so a
    // theme-supplied alpha channel here (e.g. plum's `#27273DE2`) let the
    // canvas through. Drop the alpha rather than trusting it.
    let page_background = opaque_hex(
        if theme_lightness(general_background).is_some_and(|value| value < 0.5) {
            buffer_background
        } else {
            general_background
        },
    );
    let info = buffer_url;
    let warning = buffer_action;
    let primary_button = get(&["buttons", "primary", "background_selected"], "#313244");
    let primary_button = if primary_button.is_empty() {
        get(&["buffer", "background_title_bar"], "#181825")
    } else {
        primary_button
    };
    let muted = {
        let topic = get(&["buffer", "topic"], "#7f849c");
        if topic == text_primary {
            text_secondary
        } else {
            topic
        }
    };
    let page_border = get(&["general", "border"], "#45475a");
    let card_background = opaque_hex(buffer_background);
    let button_primary_background = {
        let selected = get(&["buttons", "primary", "background_selected"], "");
        if !selected.is_empty() {
            selected
        } else {
            let background = get(&["buttons", "primary", "background"], "");
            if background.is_empty() {
                general_background
            } else {
                background
            }
        }
    };
    // A status pill is text, so its foreground has to clear the AA floor
    // against the card background it sits on. The themes' own semantic tokens
    // are not contrast-safe on their own — several bundled themes give
    // `text.success` a mid tone on a near-white card — so each pill colour is
    // derived from the theme's token and moved to a lightness that clears the
    // floor. `sparse` has no token of its own: it sits between the warning and
    // the error hue.
    let pill_sparse_base =
        mix_theme_colors(warning, text_error, 0.5).unwrap_or_else(|| warning.to_owned());
    let pill_bases = [
        ("neutral", muted),
        ("success", text_success),
        ("info", info),
        ("warning", warning),
        ("sparse", pill_sparse_base.as_str()),
        ("error", text_error),
    ];
    let pill_values = PILL_ROLES
        .iter()
        .zip(pill_bases.iter())
        .map(|((role, ladder), (_, base))| {
            let color = theme_pill_color(base, &card_background, *ladder)
                .unwrap_or_else(|| base.to_string());
            (format!("--pill-{role}"), color)
        })
        .collect::<Vec<_>>();
    let values = [
        ("--page-bg", page_background.to_owned()),
        ("--page-text", text_primary.to_owned()),
        ("--page-border", page_border.to_owned()),
        ("--topbar-bg", general_background.to_owned()),
        ("--topbar-text", text_primary.to_owned()),
        ("--topbar-border", page_border.to_owned()),
        ("--nav-text", text_secondary.to_owned()),
        (
            "--nav-hover-bg",
            get(&["buffer", "highlight"], "#45475a").to_owned(),
        ),
        ("--nav-active-bg", primary_button.to_owned()),
        ("--nav-active-text", text_primary.to_owned()),
        ("--card-bg", card_background.to_owned()),
        ("--card-border", page_border.to_owned()),
        ("--table-header-bg", buffer_title.to_owned()),
        ("--table-header-text", text_secondary.to_owned()),
        (
            "--table-border",
            get(&["general", "horizontal_rule"], "#313244").to_owned(),
        ),
        ("--text-muted", muted.to_owned()),
        ("--text-secondary", text_secondary.to_owned()),
        ("--color-success", text_success.to_owned()),
        ("--color-error", text_error.to_owned()),
        ("--color-warning", warning.to_owned()),
        ("--color-info", info.to_owned()),
        ("--button-primary-bg", button_primary_background.to_owned()),
        ("--button-primary-text", text_primary.to_owned()),
        (
            "--chip-bg",
            mix_theme_colors(&page_background, text_primary, 0.06)
                .unwrap_or_else(|| "#313244".to_owned()),
        ),
        (
            "--chip-border",
            mix_theme_colors(&page_background, text_primary, 0.14)
                .unwrap_or_else(|| "#45475a".to_owned()),
        ),
        ("--button-bg", card_background.to_owned()),
        (
            "--button-border",
            mix_theme_colors(&card_background, text_primary, 0.18)
                .unwrap_or_else(|| page_border.to_owned()),
        ),
        (
            "--button-bg-hover",
            mix_theme_colors(&card_background, text_primary, 0.08)
                .unwrap_or_else(|| card_background.to_owned()),
        ),
        (
            "--button-bg-active",
            mix_theme_colors(&card_background, info, 0.20)
                .unwrap_or_else(|| card_background.to_owned()),
        ),
        ("--link-color", info.to_owned()),
        (
            "--link-color-hover",
            adjust_theme_lightness(info, 0.85).unwrap_or_else(|| info.to_owned()),
        ),
        ("--accent-color", info.to_owned()),
        (
            "--tag-default-bg",
            mix_theme_colors(&page_background, info, 0.15)
                .unwrap_or_else(|| page_background.to_owned()),
        ),
        ("--tag-default-text", info.to_owned()),
        (
            "--tag-success-bg",
            mix_theme_colors(&page_background, text_success, 0.15)
                .unwrap_or_else(|| page_background.to_owned()),
        ),
        ("--tag-success-text", text_success.to_owned()),
        (
            "--tag-warning-bg",
            mix_theme_colors(&page_background, warning, 0.15)
                .unwrap_or_else(|| page_background.to_owned()),
        ),
        ("--tag-warning-text", warning.to_owned()),
        (
            "--tag-error-bg",
            mix_theme_colors(&page_background, text_error, 0.15)
                .unwrap_or_else(|| page_background.to_owned()),
        ),
        ("--tag-error-text", text_error.to_owned()),
        (
            "--heatmap-0",
            mix_theme_colors(&page_background, text_primary, 0.06)
                .unwrap_or_else(|| page_background.to_owned()),
        ),
        (
            "--heatmap-1",
            mix_theme_colors(&page_background, text_success, 0.35)
                .unwrap_or_else(|| page_background.to_owned()),
        ),
        ("--heatmap-2", text_success.to_owned()),
        (
            "--heatmap-3",
            adjust_theme_lightness(text_success, 0.7).unwrap_or_else(|| text_success.to_owned()),
        ),
        (
            "--heatmap-4",
            adjust_theme_lightness(text_success, 0.45).unwrap_or_else(|| text_success.to_owned()),
        ),
        ("--heatmap-label-text", muted.to_owned()),
    ];
    let declarations = values
        .iter()
        .map(|(property, color)| format!("  {property}: {color};"))
        .chain(
            pill_values
                .iter()
                .map(|(property, color)| format!("  {property}: {color};")),
        )
        .collect::<Vec<_>>()
        .join("\n");
    format!(":root {{\n{declarations}\n}}")
}

/// The text roles the console reads, and the surfaces each one sits on.
///
/// The public surface derives its own palette from `theme_variables`; the
/// console reads text on more surfaces — the table header, the navigation
/// bar, a filled button, a status tag — so this table names every text role
/// and the surfaces it can land on. Background, border, fill, and pill roles
/// stay as the theme wrote them.
const CONSOLE_TEXT_ROLE_BACKGROUNDS: [(&str, &[&str]); 19] = [
    (
        "--page-text",
        &[
            "--page-bg",
            "--card-bg",
            "--chip-bg",
            "--button-bg",
            "--button-bg-hover",
            "--button-bg-active",
        ],
    ),
    ("--topbar-text", &["--topbar-bg", "--nav-hover-bg"]),
    ("--nav-text", &["--topbar-bg", "--nav-hover-bg"]),
    ("--nav-active-text", &["--nav-active-bg"]),
    ("--table-header-text", &["--table-header-bg"]),
    ("--text-muted", &["--page-bg", "--card-bg", "--chip-bg"]),
    ("--text-secondary", &["--page-bg", "--card-bg", "--chip-bg"]),
    ("--color-success", &["--page-bg", "--card-bg", "--chip-bg"]),
    ("--color-error", &["--page-bg", "--card-bg", "--chip-bg"]),
    ("--color-warning", &["--page-bg", "--card-bg", "--chip-bg"]),
    ("--color-info", &["--page-bg", "--card-bg", "--chip-bg"]),
    (
        "--link-color",
        &[
            "--page-bg",
            "--card-bg",
            "--chip-bg",
            "--button-bg",
            "--button-bg-hover",
        ],
    ),
    (
        "--link-color-hover",
        &["--page-bg", "--card-bg", "--chip-bg", "--button-bg-hover"],
    ),
    ("--button-primary-text", &["--button-primary-bg"]),
    ("--tag-default-text", &["--tag-default-bg"]),
    ("--tag-success-text", &["--tag-success-bg"]),
    ("--tag-warning-text", &["--tag-warning-bg"]),
    ("--tag-error-text", &["--tag-error-bg"]),
    ("--heatmap-label-text", &["--page-bg", "--card-bg"]),
];

/// The console's text projection of one bundled theme.
///
/// `theme_variables` stays the raw seed/pill table and the public palette's
/// only input. This projection keeps every non-text declaration as written,
/// except a nav hover surface the theme saturates so far from its bar that no
/// one text colour can clear both, and moves only a text role that misses the
/// text floor against one of the surfaces it actually sits on. The moved value
/// is the nearest one that clears the floor, using the same readability
/// derivation the theme system already owns.
pub(crate) fn console_theme_variables(name: &str) -> String {
    let mut projected = theme_variables(name);
    if projected.is_empty() {
        return projected;
    }
    project_console_nav_hover_surface(&mut projected);
    for (role, backgrounds) in CONSOLE_TEXT_ROLE_BACKGROUNDS {
        let Some(seed) = theme_css_variable(&projected, role) else {
            continue;
        };
        let surfaces = backgrounds
            .iter()
            .filter_map(|background| theme_css_variable(&projected, background))
            .collect::<Vec<_>>();
        if surfaces.is_empty() {
            continue;
        }
        let references = surfaces.iter().map(String::as_str).collect::<Vec<_>>();
        let Some(colour) =
            readable_theme_color_against_all(&seed, &references, PUBLIC_TEXT_MINIMUM_CONTRAST)
        else {
            continue;
        };
        if colour != seed {
            projected =
                projected.replace(&format!("{role}: {seed};"), &format!("{role}: {colour};"));
        }
    }
    projected
}

/// The hover surface under the console's top bar and the roles read on it.
///
/// `--nav-hover-bg` is the theme's buffer highlight: a selection colour that
/// a few bundled themes saturate well away from the bar it is drawn on (Tokyo
/// Night Storm's amber). That pair leaves no luminance clearing both, so this
/// one surface is drawn from the bar and the bar's text instead. Every other
/// background, border, fill, and pill role stays as the theme wrote it, and
/// `theme_variables` remains the public palette's input.
const CONSOLE_NAV_HOVER_SURFACE: &str = "--nav-hover-bg";
const CONSOLE_NAV_BAR_SURFACE: &str = "--topbar-bg";
const CONSOLE_NAV_HOVER_ROLES: [&str; 2] = ["--topbar-text", "--nav-text"];
/// The share of the bar's text mixed into the bar for a re-derived hover
/// surface — the same step the console's button hover already takes.
const CONSOLE_NAV_HOVER_TINT: f64 = 0.08;

/// Whether some text colour clears `floor` against the bar and its hover.
fn console_nav_hover_carries_text(bar: &str, hover: &str, role: &str, css: &str) -> bool {
    let Some(seed) = theme_css_variable(css, role) else {
        return true;
    };
    let surfaces = [bar, hover];
    let Some(colour) =
        readable_theme_color_against_all(&seed, &surfaces, PUBLIC_TEXT_MINIMUM_CONTRAST)
    else {
        return true;
    };
    surfaces.iter().all(|surface| {
        theme_contrast_ratio(&colour, surface)
            .is_some_and(|ratio| ratio >= PUBLIC_TEXT_MINIMUM_CONTRAST)
    })
}

/// Draws the nav hover surface from the bar and its text when the theme's own
/// hover surface cannot carry the bar's text alongside the bar itself.
fn project_console_nav_hover_surface(css: &mut String) {
    let Some(bar) = theme_css_variable(css.as_str(), CONSOLE_NAV_BAR_SURFACE) else {
        return;
    };
    let Some(hover) = theme_css_variable(css.as_str(), CONSOLE_NAV_HOVER_SURFACE) else {
        return;
    };
    if CONSOLE_NAV_HOVER_ROLES
        .iter()
        .all(|role| console_nav_hover_carries_text(&bar, &hover, role, css.as_str()))
    {
        return;
    }
    let Some(text) = theme_css_variable(css.as_str(), "--topbar-text") else {
        return;
    };
    let Some(derived) = mix_theme_colors(&bar, &text, CONSOLE_NAV_HOVER_TINT) else {
        return;
    };
    *css = css.replace(
        &format!("{CONSOLE_NAV_HOVER_SURFACE}: {hover};"),
        &format!("{CONSOLE_NAV_HOVER_SURFACE}: {derived};"),
    );
}

pub(crate) fn theme_bytes(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        // `default` is the first entry in `THEME_NAMES` and the value the theme
        // picker offers, but it has no TOML of its own. Alias it to the same
        // theme the config path falls back to so selecting it renders a fully
        // styled dashboard instead of an unstyled one.
        "default" => theme_bytes(DEFAULT_THEME)?,
        "Booberry" => include_bytes!("../assets/dashboard/themes/Booberry.toml"),
        "Catppuccin Latte" => {
            include_bytes!("../assets/dashboard/themes/Catppuccin Latte.toml")
        }
        "Catppuccin Macchiato" => {
            include_bytes!("../assets/dashboard/themes/Catppuccin Macchiato.toml")
        }
        "Catppuccin Mocha" => {
            include_bytes!("../assets/dashboard/themes/Catppuccin Mocha.toml")
        }
        "Cyber Red" => include_bytes!("../assets/dashboard/themes/Cyber Red.toml"),
        "Cyberpunk" => include_bytes!("../assets/dashboard/themes/Cyberpunk.toml"),
        "Dark Green" => include_bytes!("../assets/dashboard/themes/Dark Green.toml"),
        "Discord (80_ Saturation)" => {
            include_bytes!("../assets/dashboard/themes/Discord (80_ Saturation).toml")
        }
        "Discord" => include_bytes!("../assets/dashboard/themes/Discord.toml"),
        "Dracula" => include_bytes!("../assets/dashboard/themes/Dracula.toml"),
        "Ferra Light" => include_bytes!("../assets/dashboard/themes/Ferra Light.toml"),
        "Flexor Dark" => include_bytes!("../assets/dashboard/themes/Flexor Dark.toml"),
        "Gruvbox" => include_bytes!("../assets/dashboard/themes/Gruvbox.toml"),
        "Halcyon Dark" => include_bytes!("../assets/dashboard/themes/Halcyon Dark.toml"),
        "IntelliJ Light" => include_bytes!("../assets/dashboard/themes/IntelliJ Light.toml"),
        "Kanagawa" => include_bytes!("../assets/dashboard/themes/Kanagawa.toml"),
        "Macaw Dark" => include_bytes!("../assets/dashboard/themes/Macaw Dark.toml"),
        "Macaw Light" => include_bytes!("../assets/dashboard/themes/Macaw Light.toml"),
        "Matrix" => include_bytes!("../assets/dashboard/themes/Matrix.toml"),
        "Noctis Lilac" => include_bytes!("../assets/dashboard/themes/Noctis Lilac.toml"),
        "Nord" => include_bytes!("../assets/dashboard/themes/Nord.toml"),
        "Nostromo Terminal" => {
            include_bytes!("../assets/dashboard/themes/Nostromo Terminal.toml")
        }
        "One Dark" => include_bytes!("../assets/dashboard/themes/One Dark.toml"),
        "Oxocarbon" => include_bytes!("../assets/dashboard/themes/Oxocarbon.toml"),
        "Rose Pine Dawn" => include_bytes!("../assets/dashboard/themes/Rose Pine Dawn.toml"),
        "Rose Pine Moon" => include_bytes!("../assets/dashboard/themes/Rose Pine Moon.toml"),
        "Rose Pine" => include_bytes!("../assets/dashboard/themes/Rose Pine.toml"),
        "Solarized Dark" => include_bytes!("../assets/dashboard/themes/Solarized Dark.toml"),
        "Sonokai" => include_bytes!("../assets/dashboard/themes/Sonokai.toml"),
        "Tokyo Night Storm" => {
            include_bytes!("../assets/dashboard/themes/Tokyo Night Storm.toml")
        }
        "VESPER" => include_bytes!("../assets/dashboard/themes/VESPER.toml"),
        "Zenburn" => include_bytes!("../assets/dashboard/themes/Zenburn.toml"),
        "acton" => include_bytes!("../assets/dashboard/themes/acton.toml"),
        "bam" => include_bytes!("../assets/dashboard/themes/bam.toml"),
        "base16-atelier-forest-light" => {
            include_bytes!("../assets/dashboard/themes/base16-atelier-forest-light.toml")
        }
        "berlin" => include_bytes!("../assets/dashboard/themes/berlin.toml"),
        "black but with important highlights" => {
            include_bytes!("../assets/dashboard/themes/black but with important highlights.toml")
        }
        "broc" => include_bytes!("../assets/dashboard/themes/broc.toml"),
        "cork" => include_bytes!("../assets/dashboard/themes/cork.toml"),
        "ferra" => include_bytes!("../assets/dashboard/themes/ferra.toml"),
        "forest" => include_bytes!("../assets/dashboard/themes/forest.toml"),
        "lisbon" => include_bytes!("../assets/dashboard/themes/lisbon.toml"),
        "midnight" => include_bytes!("../assets/dashboard/themes/midnight.toml"),
        "oslo" => include_bytes!("../assets/dashboard/themes/oslo.toml"),
        "plum" => include_bytes!("../assets/dashboard/themes/plum.toml"),
        "portland" => include_bytes!("../assets/dashboard/themes/portland.toml"),
        "sunset" => include_bytes!("../assets/dashboard/themes/sunset.toml"),
        "tofino" => include_bytes!("../assets/dashboard/themes/tofino.toml"),
        "vanimo" => include_bytes!("../assets/dashboard/themes/vanimo.toml"),
        "vik" => include_bytes!("../assets/dashboard/themes/vik.toml"),
        _ => return None,
    })
}

pub(crate) fn theme_value<'a>(value: &'a toml::Value, path: &[&str], fallback: &'a str) -> &'a str {
    path.iter()
        .try_fold(value, |current, key| current.get(*key))
        .and_then(toml::Value::as_str)
        .unwrap_or(fallback)
}

/// Strip an 8-digit hex alpha channel, yielding the fully opaque colour. Any
/// other shape (6-digit hex, non-hex, empty) is returned untouched so the
/// existing `theme_value` fallbacks still apply.
fn opaque_hex(color: &str) -> String {
    let trimmed = color.strip_prefix('#').unwrap_or(color);
    if trimmed.len() == 8 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        color
            .get(..7)
            .map(str::to_owned)
            .unwrap_or_else(|| color.to_owned())
    } else {
        color.to_owned()
    }
}

/// WCAG AA for normal text on a public reading surface.
pub(crate) const PUBLIC_TEXT_MINIMUM_CONTRAST: f64 = 4.5;

/// WCAG 1.4.11 for a boundary that carries meaning.
pub(crate) const PUBLIC_CONTROL_MINIMUM_CONTRAST: f64 = 3.0;

/// The floor for a hairline that only separates two surfaces.
///
/// A card border separates decoration from decoration, so it is held at a
/// visibility floor rather than at the non-text contrast floor.
const PUBLIC_HAIRLINE_MINIMUM_CONTRAST: f64 = 1.15;

/// The margin above a floor.
///
/// The derivation aims slightly above the floor so that rounding a channel to
/// an integer cannot land a served value below it.
const PUBLIC_CONTRAST_MARGIN: f64 = 0.05;

/// The name the public surface resolves to when the operator has not chosen a
/// theme of its own.
///
/// It is deliberately not a bundled theme. An instance that was never edited
/// in the console must still ship a composed public face, and a theme chosen
/// for a dense data console is not one. This names the palette in
/// [`default_public_palette`].
pub(crate) const PUBLIC_DEFAULT_PALETTE: &str = "Public default";

/// The stored value that asks the public surface to match the console theme.
///
/// M019 made this inheritance implicit for every instance; ADR-0022 makes it
/// an explicit choice, so an operator who wants the console's palette says so.
pub(crate) const PUBLIC_CONSOLE_THEME_ALIAS: &str = "console";

/// The most saturated a theme-projected neutral role may render here.
///
/// A console tints its ink so a dense table scans. A reading surface must not:
/// a saturated body colour is the difference between a document and a
/// dashboard. The cap moves a neutral toward its own grey and leaves its hue
/// and lightness alone, and it never applies to a colour the operator stored.
const PUBLIC_NEUTRAL_MAX_SATURATION: f64 = 0.12;

/// The palette a theme projects onto the public surface.
///
/// The theme's own tokens are the source. Every role is projected from the
/// console token that already carries that role, and a colour that would
/// otherwise ship unreadable is moved to the nearest readable one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicPalette {
    /// The page canvas.
    pub page: String,
    /// The card surface.
    pub surface: String,
    /// The tinted surface: metric tiles, table headers, and code blocks.
    pub surface_alt: String,
    /// The body text.
    pub text: String,
    /// The secondary text.
    pub muted: String,
    /// The hairline between two surfaces.
    pub border: String,
    /// The boundary of a control that carries meaning.
    pub control_border: String,
    /// The filled primary action.
    pub primary: String,
    /// The text on the filled primary action.
    pub primary_text: String,
    /// The accent: links, the secondary action, and the status rule.
    pub accent: String,
    /// The text on a filled accent surface.
    pub accent_text: String,
}

/// The palette an instance renders when the operator has chosen no theme.
///
/// Every value here is a *seed*, exactly like a bundled theme's tokens: the
/// derivation below still checks it against every floor and still moves a
/// colour that would ship unreadable. The table is designed to clear its
/// floors as written, so the served palette is the designed one.
///
/// The composition is four decisions, not fifty colours: a graphite canvas
/// whose hue is constant and whose saturation stays under the cap, one neutral
/// ink, one neutral rule, and a single amber accent. Nothing else is a hue, so
/// there is nothing left to clash.
pub(crate) fn default_public_palette() -> PublicPalette {
    PublicPalette {
        page: "#101213".to_owned(),
        // The card surface clears the hairline floor against this page as
        // written (1.20:1). It has to: the derivation substitutes a lighter
        // step for a surface it cannot separate from the canvas, so a table
        // that missed the floor by a hundredth would silently ship the
        // substitute instead of the designed value.
        surface: "#212427".to_owned(),
        // The step above the surface that carries a metric tile, a table
        // header, or a code block. The derivation recomputes it as a mix, so
        // this value is what the hairline check falls back to.
        surface_alt: "#2d3033".to_owned(),
        text: "#e9ebed".to_owned(),
        muted: "#9ca3ab".to_owned(),
        border: "#2c3035".to_owned(),
        control_border: "#5e6973".to_owned(),
        primary: "#eef0f2".to_owned(),
        // Both filled-control foregrounds are recomputed by the fill rule,
        // which picks black or white by contrast.
        primary_text: String::new(),
        accent: "#f39f3f".to_owned(),
        accent_text: String::new(),
    }
}

/// The operator's stored appearance overrides for the public surface.
///
/// Every field is empty when the operator never chose one, and that is what
/// makes the theme the baseline rather than a dead setting. A colour that is
/// set is a *seed* for the derivation rather than a colour that skips it:
/// the seed is checked against the surfaces the role is actually read on,
/// and it moves only when it would otherwise ship unreadable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublicPaletteOverrides {
    /// The page canvas.
    pub page: String,
    /// The card surface.
    pub surface: String,
    /// The tinted surface.
    pub surface_alt: String,
    /// The body text.
    pub text: String,
    /// The secondary text.
    pub muted: String,
    /// The hairline between two surfaces.
    pub border: String,
    /// The filled primary action.
    pub primary: String,
    /// The accent: links, the secondary action, and the status rule.
    pub accent: String,
}

/// The theme the public surface renders with.
///
/// Three stored states, and each one is a decision rather than a fallback:
///
/// * empty — the code-owned public default (ADR-0022). An instance that was
///   never edited still ships a composed public face.
/// * [`PUBLIC_CONSOLE_THEME_ALIAS`] — match the console's theme. This is what
///   M019 did for every instance; it is now an explicit choice.
/// * a bundled theme name — that theme, with its neutrals capped by
///   [`cap_public_neutral_saturation`] when it is projected.
///
/// A name that is none of those normalises to the public default rather than
/// to the console's theme, so a hand-edited row can never serve an arbitrary
/// palette and can never fall back to a palette nobody designed.
pub(crate) fn resolve_public_theme<'a>(stored: &'a str, console_theme: &'a str) -> &'a str {
    let stored = stored.trim();
    if stored == PUBLIC_CONSOLE_THEME_ALIAS {
        let console_theme = console_theme.trim();
        return if console_theme.is_empty() {
            DEFAULT_THEME
        } else {
            selected_theme(console_theme)
        };
    }
    if !stored.is_empty() && THEME_NAMES.contains(&stored) {
        return stored;
    }
    PUBLIC_DEFAULT_PALETTE
}

/// A theme-projected neutral role, with its saturation capped.
///
/// The cap is exact rather than approximate: moving every channel toward the
/// colour's own HSL lightness by the same fraction scales `max - min` by that
/// fraction, so the hue is preserved and the saturation lands on the cap. A
/// colour already under the cap — which includes every colour the code-owned
/// default supplies — is returned unchanged.
fn cap_public_neutral_saturation(color: &str) -> Option<String> {
    let (red, green, blue) = parse_theme_rgb(color)?;
    let maximum = red.max(green).max(blue);
    let minimum = red.min(green).min(blue);
    let lightness = (maximum + minimum) / 2.0;
    let denominator = 1.0 - (2.0 * lightness - 1.0).abs();
    if denominator <= f64::EPSILON {
        return Some(color.to_owned());
    }
    let saturation = (maximum - minimum) / denominator;
    if saturation <= PUBLIC_NEUTRAL_MAX_SATURATION {
        return Some(color.to_owned());
    }
    let grey = format!(
        "#{:02x}{:02x}{:02x}",
        (lightness * 255.0).round() as u8,
        (lightness * 255.0).round() as u8,
        (lightness * 255.0).round() as u8
    );
    let keep = PUBLIC_NEUTRAL_MAX_SATURATION / saturation;
    mix_theme_colors(color, &grey, 1.0 - keep)
}

/// The operator's colour, or the theme's own colour.
fn seeded(overridden: &str, projected: &str) -> String {
    let overridden = overridden.trim();
    if overridden.is_empty() {
        projected.to_owned()
    } else {
        overridden.to_owned()
    }
}

/// The contrast ratio between two theme colours (WCAG 2.x).
pub(crate) fn theme_contrast_ratio(first: &str, second: &str) -> Option<f64> {
    let first = theme_relative_luminance(first)?;
    let second = theme_relative_luminance(second)?;
    let (high, low) = if first > second {
        (first, second)
    } else {
        (second, first)
    };
    Some((high + 0.05) / (low + 0.05))
}

/// Reads one `--name: value;` declaration out of a served theme stylesheet.
fn theme_css_variable(css: &str, name: &str) -> Option<String> {
    let prefix = format!("{name}: ");
    let start = css.find(&prefix)? + prefix.len();
    let rest = &css[start..];
    let end = rest.find(';')?;
    Some(rest[..end].trim().to_owned())
}

/// The nearest colour to `base` that clears `floor` against `background`.
///
/// A colour that already clears the floor is returned unchanged. Otherwise the
/// colour is moved toward black or toward white — whichever side of the
/// background can reach the floor at all — until it clears it, and the
/// movement is the smallest one that does.
fn readable_theme_color(base: &str, background: &str, floor: f64) -> Option<String> {
    let background_luminance = theme_relative_luminance(background)?;
    let base_luminance = theme_relative_luminance(base)?;
    if theme_contrast_ratio(base, background)? >= floor {
        return Some(base.to_owned());
    }
    // The floor is met with a margin, so rounding a channel to an integer
    // cannot land the served colour below it.
    let target_floor = floor + PUBLIC_CONTRAST_MARGIN;
    // A dark foreground clears the floor against a light background, and a
    // light foreground clears it against a dark one. Each side has a band
    // in which it can reach the floor at all.
    let dark_target = (background_luminance + 0.05) / target_floor - 0.05;
    let light_target = target_floor * (background_luminance + 0.05) - 0.05;
    let dark_reachable = dark_target >= 0.0;
    let light_reachable = light_target <= 1.0;
    let darken = match (dark_reachable, light_reachable) {
        (true, true) => base_luminance < background_luminance,
        (true, false) => true,
        (false, true) => false,
        (false, false) => {
            // Neither side reaches the floor. Return the end of the band with
            // the higher contrast, which is the most legible colour there is.
            let black = "#000000";
            let white = "#ffffff";
            return Some(
                if theme_contrast_ratio(black, background)?
                    >= theme_contrast_ratio(white, background)?
                {
                    black.to_owned()
                } else {
                    white.to_owned()
                },
            );
        }
    };
    let target = if darken {
        dark_target.clamp(0.0, 1.0)
    } else {
        light_target.clamp(0.0, 1.0)
    };
    if target < base_luminance {
        // Darken until the luminance reaches the target. Darkening only ever
        // increases the contrast against a light card.
        let mut low = 0.0_f64;
        let mut high = 1.0_f64;
        for _ in 0..48 {
            let mid = (low + high) / 2.0;
            let candidate = theme_darken_color(base, mid)?;
            if theme_relative_luminance(&candidate)? > target {
                high = mid;
            } else {
                low = mid;
            }
        }
        theme_darken_color(base, high)
    } else {
        // Lighten until the luminance reaches the target. Lightening only ever
        // increases the contrast against a dark card.
        let mut low = 0.0_f64;
        let mut high = 1.0_f64;
        for _ in 0..48 {
            let mid = (low + high) / 2.0;
            let candidate = theme_lighten_color(base, mid)?;
            if theme_relative_luminance(&candidate)? < target {
                low = mid;
            } else {
                high = mid;
            }
        }
        theme_lighten_color(base, high)
    }
}

/// The nearest colour to `base` that clears `floor` against every one of the
/// backgrounds it is read on.
///
/// The backgrounds of one surface share a side — a dark page carries a dark
/// card and a dark tint — so one movement normally clears them all. The loop
/// is bounded so a pathological pair cannot spin.
fn readable_theme_color_against_all(
    base: &str,
    backgrounds: &[&str],
    floor: f64,
) -> Option<String> {
    let mut current = base.to_owned();
    for _ in 0..8 {
        let failing = backgrounds.iter().find(|background| {
            theme_contrast_ratio(&current, background).is_some_and(|ratio| ratio < floor)
        });
        let Some(failing) = failing else {
            return Some(current);
        };
        current = readable_theme_color(&current, failing, floor)?;
    }
    Some(current)
}

/// The filled surface and the text that sits on it.
///
/// Black and white are the only two candidates, and the one with the higher
/// contrast wins. A fill that neither of them can sit on is moved until one
/// of them can, so a button never ships unreadable text.
fn readable_theme_fill(fill: &str) -> (String, String) {
    let black = theme_contrast_ratio("#000000", fill).unwrap_or(0.0);
    let white = theme_contrast_ratio("#ffffff", fill).unwrap_or(0.0);
    if black >= PUBLIC_TEXT_MINIMUM_CONTRAST || white >= PUBLIC_TEXT_MINIMUM_CONTRAST {
        let text = if black >= white { "#000000" } else { "#ffffff" };
        return (fill.to_owned(), text.to_owned());
    }
    let moved = readable_theme_color(fill, "#ffffff", PUBLIC_TEXT_MINIMUM_CONTRAST)
        .unwrap_or_else(|| fill.to_owned());
    let black = theme_contrast_ratio("#000000", &moved).unwrap_or(0.0);
    let white = theme_contrast_ratio("#ffffff", &moved).unwrap_or(0.0);
    let text = if black >= white { "#000000" } else { "#ffffff" };
    (moved, text.to_owned())
}

/// The palette a theme projects onto the public surface.
///
/// `operator_primary` and `operator_accent` are the operator's own
/// branding colours. An empty value means the operator never chose one, and
/// the theme supplies it. A value the operator did choose wins over the
/// theme's, and is checked against the theme's surfaces the same way the
/// theme's own colours are.
pub(crate) fn public_palette(
    theme_name: &str,
    overrides: &PublicPaletteOverrides,
) -> PublicPalette {
    // Two palette sources, one derivation. The public default is a code-owned
    // palette; every other name reads a bundled theme. Both arrive here as the
    // same seed table, so the floors are checked in exactly one place.
    let seeds = if theme_name == PUBLIC_DEFAULT_PALETTE {
        default_public_palette()
    } else {
        let css = theme_variables(selected_theme(theme_name));
        let css = if css.is_empty() {
            theme_variables(DEFAULT_THEME)
        } else {
            css
        };
        let token = |name: &str| theme_css_variable(&css, name).unwrap_or_default();
        // A console theme's neutrals are capped before they seed anything: the
        // page, the panels, the ink, the secondary ink, and the hairline. The
        // accent and the filled primary keep the theme's hue, because they are
        // the identity the operator chose.
        let neutral = |name: &str| {
            let value = token(name);
            cap_public_neutral_saturation(&value).unwrap_or(value)
        };
        PublicPalette {
            page: neutral("--page-bg"),
            surface: neutral("--card-bg"),
            surface_alt: neutral("--chip-bg"),
            text: neutral("--page-text"),
            muted: neutral("--text-muted"),
            border: neutral("--page-border"),
            control_border: neutral("--page-border"),
            primary: token("--button-primary-bg"),
            primary_text: String::new(),
            accent: token("--link-color"),
            accent_text: String::new(),
        }
    };
    let PublicPalette {
        page,
        surface: card,
        surface_alt: chip,
        text: text_base,
        muted: muted_base,
        border: border_base,
        control_border: control_border_base,
        accent: link_base,
        primary: button_base,
        ..
    } = seeds;

    // The page canvas settles first: every other role is read on it, so an
    // operator's canvas is the base the rest of the derivation is measured
    // against.
    let page = seeded(&overrides.page, &page);

    // The card surface. A theme whose card background is indistinguishable
    // from its page background would render every panel as an outline on
    // the canvas. The console's own chip colour is the elevation it uses for
    // the same reason. An operator's surface is honoured as chosen, and is
    // moved only when it would be indistinguishable from their canvas.
    let surface = match overrides.surface.trim() {
        "" => {
            if theme_contrast_ratio(&card, &page)
                .is_some_and(|ratio| ratio >= PUBLIC_HAIRLINE_MINIMUM_CONTRAST)
            {
                card
            } else if theme_contrast_ratio(&chip, &page)
                .is_some_and(|ratio| ratio >= PUBLIC_HAIRLINE_MINIMUM_CONTRAST)
            {
                chip
            } else {
                mix_theme_colors(&page, &text_base, 0.10).unwrap_or(card)
            }
        }
        chosen => readable_theme_color(chosen, &page, PUBLIC_HAIRLINE_MINIMUM_CONTRAST)
            .unwrap_or_else(|| chosen.to_owned()),
    };

    // The body text is read on the page and on the card first, because the
    // tinted surface is one step above the card and is derived from the text
    // the card carries. An operator's text is a seed for that derivation
    // rather than a colour that skips it.
    let text_seed = seeded(&overrides.text, &text_base);
    let muted_seed = seeded(&overrides.muted, &muted_base);
    let border_seed = seeded(&overrides.border, &border_base);
    // The tinted surface holds a metric tile, a table header row, and a code
    // block, so it sits one step above the card, in the direction of the
    // text. An operator's own tinted surface is honoured as chosen.
    let surface_alt = match overrides.surface_alt.trim() {
        "" => mix_theme_colors(&surface, &text_seed, 0.06).unwrap_or_else(|| surface.clone()),
        chosen => chosen.to_owned(),
    };
    // The text is then re-checked against the tinted surface as well.
    let text = readable_theme_color_against_all(
        &text_seed,
        &[&page, &surface, &surface_alt],
        PUBLIC_TEXT_MINIMUM_CONTRAST,
    )
    .unwrap_or_else(|| text_base.clone());
    let muted = readable_theme_color_against_all(
        &muted_seed,
        &[&page, &surface, &surface_alt],
        PUBLIC_TEXT_MINIMUM_CONTRAST,
    )
    .unwrap_or_else(|| muted_base.clone());
    let border = readable_theme_color(&border_seed, &page, PUBLIC_HAIRLINE_MINIMUM_CONTRAST)
        .unwrap_or_else(|| border_base.clone());
    // The control boundary. A console theme carries one border token for both
    // the hairline and the outline of a control, so its two seeds are the same
    // colour and the lift below is what makes an outline legible at all. The
    // code-owned default supplies a second, lighter seed, because a hairline
    // and a control outline are different roles; that designed value already
    // clears the floor, so it is served as written. An operator's border
    // override feeds both roles, so it stays the seed here too.
    let control_seed = if overrides.border.trim().is_empty() {
        &control_border_base
    } else {
        &border_seed
    };
    let control_border = readable_theme_color(control_seed, &page, PUBLIC_CONTROL_MINIMUM_CONTRAST)
        .unwrap_or_else(|| control_seed.to_owned());
    let theme_accent = readable_theme_color_against_all(
        &link_base,
        &[&page, &surface, &surface_alt],
        PUBLIC_TEXT_MINIMUM_CONTRAST,
    )
    .unwrap_or_else(|| link_base.clone());

    // The filled primary action. A theme's own primary button colour is used
    // when it is discernible against the page. When it is not, the accent is
    // used one step toward the page, so that the filled action stays
    // distinguishable from the accent it is derived from.
    let accent_step =
        mix_theme_colors(&theme_accent, &page, 0.30).unwrap_or_else(|| theme_accent.clone());
    let theme_primary = if theme_contrast_ratio(&button_base, &page)
        .is_some_and(|ratio| ratio >= PUBLIC_CONTROL_MINIMUM_CONTRAST)
    {
        button_base
    } else if theme_contrast_ratio(&accent_step, &page)
        .is_some_and(|ratio| ratio >= PUBLIC_CONTROL_MINIMUM_CONTRAST)
    {
        accent_step
    } else {
        theme_accent.clone()
    };

    let primary = if overrides.primary.trim().is_empty() {
        theme_primary
    } else {
        let candidate = overrides.primary.trim();
        readable_theme_color(candidate, &page, PUBLIC_CONTROL_MINIMUM_CONTRAST)
            .unwrap_or_else(|| candidate.to_owned())
    };
    let accent = if overrides.accent.trim().is_empty() {
        theme_accent
    } else {
        let candidate = overrides.accent.trim();
        readable_theme_color_against_all(
            candidate,
            &[&page, &surface, &surface_alt],
            PUBLIC_TEXT_MINIMUM_CONTRAST,
        )
        .unwrap_or_else(|| candidate.to_owned())
    };

    let (primary, primary_text) = readable_theme_fill(&primary);
    let (accent, accent_text) = readable_theme_fill(&accent);

    PublicPalette {
        page,
        surface,
        surface_alt,
        text,
        muted,
        border,
        control_border,
        primary,
        primary_text,
        accent,
        accent_text,
    }
}

/// The `:root` block a public page carries for the selected theme.
pub(crate) fn public_palette_css(palette: &PublicPalette) -> String {
    let dark = theme_relative_luminance(&palette.page).is_some_and(|luminance| luminance < 0.175);
    let scheme = if dark { "dark" } else { "light" };
    // The precision design system raises a surface with a soft shadow rather
    // than a hard offset, so the shadow colour is the canvas carried one
    // step towards black: the shadow reads as depth on a light palette and
    // as a soft vignette on a dark one.
    let shadow =
        mix_theme_colors(&palette.page, "#000000", 0.55).unwrap_or_else(|| palette.page.clone());
    format!(
        ":root{{\n--site-page:{};\n--site-surface:{};\n--site-surface-2:{};\n--site-text:{};\n--site-muted:{};\n--site-border:{};\n--site-border-strong:{};\n--site-primary:{};\n--site-primary-text:{};\n--site-accent:{};\n--site-accent-text:{};\n--site-shadow:0 18px 44px -28px {};\n--site-raise:0 1px 2px {},0 12px 28px -14px {};\n--site-step:3px;\ncolor-scheme:{};\n}}",
        palette.page,
        palette.surface,
        palette.surface_alt,
        palette.text,
        palette.muted,
        palette.border,
        palette.control_border,
        palette.primary,
        palette.primary_text,
        palette.accent,
        palette.accent_text,
        shadow,
        shadow,
        shadow,
        scheme,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pill variables the stylesheet reads, in the order the guard checks
    /// them.
    const PILL_VARIABLES: [&str; 6] = [
        "--pill-neutral",
        "--pill-success",
        "--pill-info",
        "--pill-warning",
        "--pill-sparse",
        "--pill-error",
    ];

    /// Every pill foreground that misses the floor against the card background
    /// the server serves for this theme.
    ///
    /// The guard reads the served stylesheet rather than a separate table so a
    /// theme change cannot silently invalidate it: the values it measures are
    /// exactly the values the browser resolves.
    fn pill_contrast_violations(css: &str) -> Vec<String> {
        let Some(card_background) = theme_css_variable(css, "--card-bg") else {
            return vec!["--card-bg is missing".to_owned()];
        };
        let mut violations = Vec::new();
        for variable in PILL_VARIABLES {
            let Some(foreground) = theme_css_variable(css, variable) else {
                violations.push(format!("{variable} is missing"));
                continue;
            };
            let Some(ratio) = theme_contrast_ratio(&foreground, &card_background) else {
                violations.push(format!("{variable} is not a colour"));
                continue;
            };
            if ratio < PILL_MINIMUM_CONTRAST {
                violations.push(format!(
                    "{variable} {foreground} on {card_background} is {ratio:.2}:1"
                ));
            }
        }
        violations
    }

    /// The Euclidean distance between two colours, in 0-255 channel units.
    fn pill_color_distance(first: &str, second: &str) -> Option<f64> {
        let (first, second) = (parse_theme_rgb(first)?, parse_theme_rgb(second)?);
        let distance = (first.0 - second.0).powi(2)
            + (first.1 - second.1).powi(2)
            + (first.2 - second.2).powi(2);
        Some(distance.sqrt() * 255.0)
    }

    /// Two pills that render the same colour are not distinguishable, so the
    /// guard refuses a theme whose roles collide.
    const PILL_MINIMUM_DISTANCE: f64 = 12.0;

    fn pill_distinguishability_violations(css: &str) -> Vec<String> {
        let mut violations = Vec::new();
        let mut colors: Vec<(&str, String)> = Vec::new();
        for variable in PILL_VARIABLES {
            if let Some(value) = theme_css_variable(css, variable) {
                colors.push((variable, value));
            }
        }
        for (index, (first_name, first)) in colors.iter().enumerate() {
            for (second_name, second) in colors.iter().skip(index + 1) {
                let Some(distance) = pill_color_distance(first, second) else {
                    violations.push(format!("{first_name} or {second_name} is not a colour"));
                    continue;
                };
                if distance < PILL_MINIMUM_DISTANCE {
                    violations.push(format!(
                        "{first_name} {first} and {second_name} {second} are {distance:.1} apart"
                    ));
                }
            }
        }
        violations
    }

    #[test]
    fn every_bundled_theme_serves_contrast_safe_pill_foregrounds() {
        for name in THEME_NAMES {
            let css = theme_variables(name);
            assert_eq!(
                pill_contrast_violations(&css),
                Vec::<String>::new(),
                "theme {name:?} serves a pill that misses the contrast floor"
            );
        }
    }

    #[test]
    fn every_bundled_theme_keeps_its_pill_roles_distinguishable() {
        for name in THEME_NAMES {
            let css = theme_variables(name);
            assert_eq!(
                pill_distinguishability_violations(&css),
                Vec::<String>::new(),
                "theme {name:?} collapses two pill roles onto one colour"
            );
        }
    }

    #[test]
    fn the_contrast_guard_rejects_a_deliberate_regression() {
        // A guard that cannot fail proves nothing, so a deliberately unreadable
        // pill colour has to be rejected.
        let css = theme_variables(DEFAULT_THEME);
        assert_eq!(pill_contrast_violations(&css), Vec::<String>::new());
        let card_background = theme_css_variable(&css, "--card-bg").expect("card background");
        let success = theme_css_variable(&css, "--pill-success").expect("success pill");
        let regressed = css.replace(
            &format!("--pill-success: {success};"),
            &format!("--pill-success: {card_background};"),
        );
        let violations = pill_contrast_violations(&regressed);
        assert!(
            !violations.is_empty(),
            "the guard accepted a pill foreground that matches the card background"
        );
    }

    #[test]
    fn the_distinguishability_guard_rejects_a_collapsed_role() {
        let css = theme_variables(DEFAULT_THEME);
        let success = theme_css_variable(&css, "--pill-success").expect("success pill");
        let warning = theme_css_variable(&css, "--pill-warning").expect("warning pill");
        let collapsed = css.replace(
            &format!("--pill-warning: {warning};"),
            &format!("--pill-warning: {success};"),
        );
        let violations = pill_distinguishability_violations(&collapsed);
        assert!(
            !violations.is_empty(),
            "the guard accepted two pill roles that render the same colour"
        );
    }

    #[test]
    fn the_pill_palette_is_derived_from_the_theme_not_from_a_fixed_table() {
        // Two themes with different card backgrounds must not produce the same
        // pill foregrounds: the colours are derived, not copied.
        let light = theme_variables("Catppuccin Latte");
        let dark = theme_variables("Nord");
        assert_ne!(
            theme_css_variable(&light, "--pill-success"),
            theme_css_variable(&dark, "--pill-success")
        );
    }

    /// The contrast of one public colour against one surface.
    fn public_contrast(colour: &str, background: &str) -> f64 {
        theme_contrast_ratio(colour, background)
            .unwrap_or_else(|| panic!("{colour} or {background} is not a colour"))
    }

    #[test]
    fn every_bundled_theme_serves_a_readable_public_palette() {
        for name in THEME_NAMES {
            let palette = public_palette(name, &PublicPaletteOverrides::default());
            for (role, colour) in [
                ("text", palette.text.as_str()),
                ("muted", palette.muted.as_str()),
            ] {
                for background in [
                    palette.page.as_str(),
                    palette.surface.as_str(),
                    palette.surface_alt.as_str(),
                ] {
                    let ratio = public_contrast(colour, background);
                    assert!(
                        ratio >= PUBLIC_TEXT_MINIMUM_CONTRAST,
                        "theme {name:?}: {role} {colour} on {background} is {ratio:.2}:1"
                    );
                }
            }
            // The accent carries link text, and a link can sit on the tinted
            // surface as well as on the page and the card: the documentation
            // navigation paints its current item with that surface.
            for background in [
                palette.page.as_str(),
                palette.surface.as_str(),
                palette.surface_alt.as_str(),
            ] {
                let ratio = public_contrast(&palette.accent, background);
                assert!(
                    ratio >= PUBLIC_TEXT_MINIMUM_CONTRAST,
                    "theme {name:?}: accent {} on {background} is {ratio:.2}:1",
                    palette.accent
                );
            }
            let boundary = public_contrast(&palette.control_border, &palette.page);
            assert!(
                boundary >= PUBLIC_CONTROL_MINIMUM_CONTRAST,
                "theme {name:?}: the control boundary {} on {} is {boundary:.2}:1",
                palette.control_border,
                palette.page
            );
            for (role, fill, text) in [
                (
                    "primary",
                    palette.primary.as_str(),
                    palette.primary_text.as_str(),
                ),
                (
                    "accent",
                    palette.accent.as_str(),
                    palette.accent_text.as_str(),
                ),
            ] {
                let ratio = public_contrast(text, fill);
                assert!(
                    ratio >= PUBLIC_TEXT_MINIMUM_CONTRAST,
                    "theme {name:?}: the {role} text {text} on {fill} is {ratio:.2}:1"
                );
            }
        }
    }

    #[test]
    fn a_readable_colour_is_emitted_unchanged_and_an_unreadable_one_is_moved() {
        let background = "#ffffff";
        let readable = "#000000";
        assert_eq!(
            readable_theme_color(readable, background, PUBLIC_TEXT_MINIMUM_CONTRAST),
            Some(readable.to_owned()),
            "a colour that already clears its floor must not be moved"
        );
        let moved = readable_theme_color("#ffffff", background, PUBLIC_TEXT_MINIMUM_CONTRAST)
            .expect("an unreadable colour is moved");
        assert_ne!(moved, "#ffffff");
        assert!(
            public_contrast(&moved, background) >= PUBLIC_TEXT_MINIMUM_CONTRAST,
            "the moved colour {moved} still misses the floor"
        );
    }

    #[test]
    fn an_operator_colour_wins_and_an_unset_one_inherits_the_theme() {
        let inherited = public_palette(DEFAULT_THEME, &PublicPaletteOverrides::default());
        let chosen = public_palette(
            DEFAULT_THEME,
            &PublicPaletteOverrides {
                primary: "#ff0000".to_owned(),
                accent: "#00ff00".to_owned(),
                ..PublicPaletteOverrides::default()
            },
        );
        assert_eq!(chosen.primary, "#ff0000");
        assert_eq!(chosen.accent, "#00ff00");
        assert_ne!(
            inherited.primary, chosen.primary,
            "an unset branding colour must inherit the theme's"
        );
        assert_ne!(
            inherited.accent, chosen.accent,
            "an unset branding colour must inherit the theme's"
        );
    }

    #[test]
    fn the_public_palette_is_derived_from_the_theme_not_from_a_fixed_table() {
        let light = public_palette("Catppuccin Latte", &PublicPaletteOverrides::default());
        let dark = public_palette("Nord", &PublicPaletteOverrides::default());
        assert_ne!(light.page, dark.page);
        assert_ne!(light.text, dark.text);
        assert_ne!(light.accent, dark.accent);
    }

    #[test]
    fn an_operator_override_wins_and_an_absent_one_inherits_the_theme() {
        let inherited = public_palette(DEFAULT_THEME, &PublicPaletteOverrides::default());
        let overridden = public_palette(
            DEFAULT_THEME,
            &PublicPaletteOverrides {
                page: "#101820".to_owned(),
                text: "#f2f2f2".to_owned(),
                ..PublicPaletteOverrides::default()
            },
        );
        assert_eq!(overridden.page, "#101820");
        assert_eq!(
            overridden.text, "#f2f2f2",
            "a colour that already clears its floor must be emitted unchanged"
        );
        assert_ne!(inherited.page, overridden.page);
        assert_ne!(inherited.text, overridden.text);
    }

    #[test]
    fn an_override_that_would_ship_unreadable_is_moved() {
        let palette = public_palette(
            DEFAULT_THEME,
            &PublicPaletteOverrides {
                page: "#ffffff".to_owned(),
                surface: "#ebebeb".to_owned(),
                surface_alt: "#dcdcdc".to_owned(),
                text: "#fdfdfd".to_owned(),
                ..PublicPaletteOverrides::default()
            },
        );
        assert_ne!(
            palette.text, "#fdfdfd",
            "a colour that cannot be read must be moved"
        );
        for background in [
            palette.page.as_str(),
            palette.surface.as_str(),
            palette.surface_alt.as_str(),
        ] {
            let ratio = public_contrast(&palette.text, background);
            assert!(
                ratio >= PUBLIC_TEXT_MINIMUM_CONTRAST,
                "the moved text {} on {background} is {ratio:.2}:1",
                palette.text
            );
        }
    }

    #[test]
    fn an_override_is_measured_against_the_surfaces_the_operator_also_chose() {
        // A light canvas with the theme's own dark card is a choice the
        // operator made, and the text is checked against both of them.
        let palette = public_palette(
            DEFAULT_THEME,
            &PublicPaletteOverrides {
                page: "#ffffff".to_owned(),
                surface: "#f4f4f4".to_owned(),
                surface_alt: "#ededed".to_owned(),
                text: "#ffffff".to_owned(),
                ..PublicPaletteOverrides::default()
            },
        );
        for background in [
            palette.page.as_str(),
            palette.surface.as_str(),
            palette.surface_alt.as_str(),
        ] {
            let ratio = public_contrast(&palette.text, background);
            assert!(
                ratio >= PUBLIC_TEXT_MINIMUM_CONTRAST,
                "the text {} on {background} is {ratio:.2}:1",
                palette.text
            );
        }
    }

    /// The saturation of a colour, as HSL defines it.
    fn public_saturation(colour: &str) -> f64 {
        let (red, green, blue) =
            parse_theme_rgb(colour).unwrap_or_else(|| panic!("{colour} is not a colour"));
        let maximum = red.max(green).max(blue);
        let minimum = red.min(green).min(blue);
        let lightness = (maximum + minimum) / 2.0;
        let denominator = 1.0 - (2.0 * lightness - 1.0).abs();
        if denominator <= f64::EPSILON {
            return 0.0;
        }
        (maximum - minimum) / denominator
    }

    #[test]
    fn the_public_default_is_composed_and_clears_every_floor() {
        let palette = public_palette(PUBLIC_DEFAULT_PALETTE, &PublicPaletteOverrides::default());
        let surfaces = [
            palette.page.as_str(),
            palette.surface.as_str(),
            palette.surface_alt.as_str(),
        ];
        for (role, colour) in [
            ("text", palette.text.as_str()),
            ("muted", palette.muted.as_str()),
            ("accent", palette.accent.as_str()),
        ] {
            for background in surfaces {
                let ratio = public_contrast(colour, background);
                assert!(
                    ratio >= PUBLIC_TEXT_MINIMUM_CONTRAST,
                    "the public default's {role} {colour} on {background} is {ratio:.2}:1"
                );
            }
        }
        let boundary = public_contrast(&palette.control_border, &palette.page);
        assert!(
            boundary >= PUBLIC_CONTROL_MINIMUM_CONTRAST,
            "the public default's control boundary is {boundary:.2}:1 as chosen"
        );
        for (role, fill, text) in [
            (
                "primary",
                palette.primary.as_str(),
                palette.primary_text.as_str(),
            ),
            (
                "accent",
                palette.accent.as_str(),
                palette.accent_text.as_str(),
            ),
        ] {
            let ratio = public_contrast(text, fill);
            assert!(
                ratio >= PUBLIC_TEXT_MINIMUM_CONTRAST,
                "the public default's {role} text {text} on {fill} is {ratio:.2}:1"
            );
        }
        // One hue, and it is the accent: every neutral the default
        // supplies is already under the cap it applies to themed colours,
        // so the served palette is the designed one rather than a moved
        // one.
        for colour in [
            palette.page.as_str(),
            palette.surface.as_str(),
            palette.surface_alt.as_str(),
            palette.text.as_str(),
            palette.muted.as_str(),
            palette.border.as_str(),
            palette.control_border.as_str(),
        ] {
            let saturation = public_saturation(colour);
            assert!(
                saturation <= PUBLIC_NEUTRAL_MAX_SATURATION + 0.04,
                "the public default's neutral {colour} is {saturation:.3} saturated"
            );
        }
        assert!(
            public_saturation(&palette.accent) > 0.5,
            "the accent {} carries the only hue on the page",
            palette.accent
        );
    }

    #[test]
    fn the_served_default_is_the_designed_one_not_a_substitute() {
        // A surface the derivation cannot separate from the canvas is
        // replaced by a lighter step, and an accent that misses a floor is
        // moved until it clears it. Both substitutions are correct, and both
        // would hide a table that disagrees with its own floors: the page
        // would still pass every contrast assertion while rendering colours
        // nobody designed. This asserts the table is served as written.
        let designed = default_public_palette();
        let served = public_palette(PUBLIC_DEFAULT_PALETTE, &PublicPaletteOverrides::default());
        assert_eq!(
            served.page, designed.page,
            "the canvas is served as designed"
        );
        assert_eq!(
            served.surface, designed.surface,
            "the card surface is served as designed, not replaced by the chip step"
        );
        assert_eq!(served.text, designed.text, "the ink is served as designed");
        assert_eq!(
            served.muted, designed.muted,
            "the secondary ink is served as designed"
        );
        assert_eq!(
            served.border, designed.border,
            "the hairline is served as designed"
        );
        assert_eq!(
            served.control_border, designed.control_border,
            "the control boundary is served as designed"
        );
        assert_eq!(
            served.accent, designed.accent,
            "the accent is served as designed"
        );
        assert_eq!(
            served.primary, designed.primary,
            "the filled action is served as designed"
        );
    }

    #[test]
    fn a_themed_neutral_is_capped_and_an_operator_colour_is_not() {
        let capped = cap_public_neutral_saturation("#e83868").expect("#e83868 is a colour");
        assert!(
            public_saturation(&capped) <= PUBLIC_NEUTRAL_MAX_SATURATION + 0.01,
            "a themed body ink must be capped, not merely dimmed: {capped}"
        );
        let themed = public_palette("Cyber Red", &PublicPaletteOverrides::default());
        assert!(
            public_saturation(&themed.text) < 0.35,
            "a themed body ink must not keep a saturated hue: {}",
            themed.text
        );
        assert!(
            public_saturation(&themed.accent) > 0.15,
            "the accent keeps the theme's hue: {}",
            themed.accent
        );
        // The operator's own colour is a seed, never a value the cap renames:
        // this one already clears its floor, so it is served as stored.
        let stored = public_palette(
            "Cyber Red",
            &PublicPaletteOverrides {
                text: "#f2c8d4".to_owned(),
                ..PublicPaletteOverrides::default()
            },
        );
        assert_eq!(
            stored.text, "#f2c8d4",
            "an operator's colour is not capped and is emitted unchanged when it clears its floor"
        );
    }

    #[test]
    fn the_public_theme_resolves_through_three_stored_states() {
        assert_eq!(
            resolve_public_theme("", "Nord"),
            PUBLIC_DEFAULT_PALETTE,
            "an absent stored theme is the code-owned public default, not the console's"
        );
        assert_eq!(
            resolve_public_theme("console", "Nord"),
            "Nord",
            "the console alias matches the console's theme"
        );
        assert_eq!(
            resolve_public_theme("console", ""),
            DEFAULT_THEME,
            "an empty console theme resolves to the built-in default"
        );
        assert_eq!(
            resolve_public_theme("Cyber Red", "Nord"),
            "Cyber Red",
            "a stored bundled theme wins"
        );
        assert_eq!(
            resolve_public_theme("not-a-theme", "Nord"),
            PUBLIC_DEFAULT_PALETTE,
            "an unknown stored theme normalises to the public default"
        );
    }

    /// The stylesheet's declarations, in order, without `:root` or braces.
    fn theme_declarations(css: &str) -> Vec<(String, String)> {
        css.lines()
            .filter_map(|line| {
                let line = line.trim();
                let rest = line.strip_prefix("--")?.strip_suffix(';')?;
                let (name, value) = rest.split_once(": ")?;
                Some((format!("--{name}"), value.to_owned()))
            })
            .collect()
    }

    /// Every console text role that misses the floor against one of its surfaces.
    fn console_text_contrast_violations(css: &str) -> Vec<String> {
        let mut violations = Vec::new();
        for (role, backgrounds) in CONSOLE_TEXT_ROLE_BACKGROUNDS {
            let Some(foreground) = theme_css_variable(css, role) else {
                violations.push(format!("{role} is missing"));
                continue;
            };
            for background in backgrounds {
                let Some(surface) = theme_css_variable(css, background) else {
                    continue;
                };
                let Some(ratio) = theme_contrast_ratio(&foreground, &surface) else {
                    violations.push(format!("{role} or {background} is not a colour"));
                    continue;
                };
                if ratio < PUBLIC_TEXT_MINIMUM_CONTRAST {
                    violations.push(format!(
                        "{role} {foreground} on {background} {surface} is {ratio:.2}:1"
                    ));
                }
            }
        }
        violations
    }

    #[test]
    fn every_bundled_theme_serves_a_readable_console_projection() {
        for name in THEME_NAMES {
            let css = console_theme_variables(name);
            assert_eq!(
                console_text_contrast_violations(&css),
                Vec::<String>::new(),
                "theme {name:?} serves console text that misses the floor"
            );
        }
    }

    #[test]
    fn the_console_projection_moves_only_text_roles_and_one_unsafe_hover_surface() {
        let text_roles = CONSOLE_TEXT_ROLE_BACKGROUNDS
            .iter()
            .map(|(role, _)| *role)
            .collect::<Vec<_>>();
        for name in THEME_NAMES {
            let raw_css = theme_variables(name);
            let raw = theme_declarations(&raw_css);
            let projected = theme_declarations(&console_theme_variables(name));
            assert_eq!(raw.len(), 52, "the raw theme variable count must not move");
            assert_eq!(
                projected.len(),
                52,
                "the console projection must not add or drop a variable"
            );
            let bar = theme_css_variable(&raw_css, CONSOLE_NAV_BAR_SURFACE).unwrap_or_default();
            let hover = theme_css_variable(&raw_css, CONSOLE_NAV_HOVER_SURFACE).unwrap_or_default();
            let hover_is_unsafe = !CONSOLE_NAV_HOVER_ROLES
                .iter()
                .all(|role| console_nav_hover_carries_text(&bar, &hover, role, &raw_css));
            for ((raw_name, raw_value), (projected_name, projected_value)) in
                raw.into_iter().zip(projected)
            {
                assert_eq!(raw_name, projected_name);
                if text_roles.contains(&raw_name.as_str()) {
                    continue;
                }
                if raw_name == CONSOLE_NAV_HOVER_SURFACE && hover_is_unsafe {
                    assert_ne!(
                        raw_value, projected_value,
                        "{name:?} kept a nav hover surface that no text colour clears"
                    );
                    continue;
                }
                assert_eq!(
                    raw_value, projected_value,
                    "{name:?} moved {raw_name}, which is neither a text role nor an unsafe hover surface"
                );
            }
        }
    }

    #[test]
    fn the_saturated_nav_hover_surface_is_drawn_from_the_bar() {
        let name = "Tokyo Night Storm";
        let raw = theme_variables(name);
        let projected = console_theme_variables(name);
        let bar = theme_css_variable(&raw, CONSOLE_NAV_BAR_SURFACE).expect("top bar surface");
        let text = theme_css_variable(&raw, "--topbar-text").expect("top bar text");
        assert_eq!(
            theme_css_variable(&projected, CONSOLE_NAV_HOVER_SURFACE).as_deref(),
            mix_theme_colors(&bar, &text, CONSOLE_NAV_HOVER_TINT).as_deref(),
            "a saturated hover surface is drawn from the bar and the bar's text"
        );
        assert_eq!(
            theme_css_variable(&projected, "--nav-text"),
            theme_css_variable(&raw, "--nav-text"),
            "the theme's own nav text already clears the re-derived hover surface"
        );
        assert_eq!(
            theme_css_variable(&projected, "--topbar-text"),
            theme_css_variable(&raw, "--topbar-text"),
            "the theme's own bar text already clears the re-derived hover surface"
        );
    }

    #[test]
    fn the_console_projection_guard_rejects_a_regression() {
        let css = console_theme_variables(DEFAULT_THEME);
        assert_eq!(console_text_contrast_violations(&css), Vec::<String>::new());
        let page_text = theme_css_variable(&css, "--page-text").expect("page text");
        let card_background = theme_css_variable(&css, "--card-bg").expect("card background");
        let regressed = css.replace(
            &format!("--page-text: {page_text};"),
            &format!("--page-text: {card_background};"),
        );
        assert!(
            !console_text_contrast_violations(&regressed).is_empty(),
            "the console guard accepted text that matches its own surface"
        );
        let storm = console_theme_variables("Tokyo Night Storm");
        let hover = theme_css_variable(&storm, CONSOLE_NAV_HOVER_SURFACE).expect("hover surface");
        let raw_hover = theme_css_variable(
            &theme_variables("Tokyo Night Storm"),
            CONSOLE_NAV_HOVER_SURFACE,
        )
        .expect("raw hover surface");
        let restored = storm.replace(
            &format!("{CONSOLE_NAV_HOVER_SURFACE}: {hover};"),
            &format!("{CONSOLE_NAV_HOVER_SURFACE}: {raw_hover};"),
        );
        assert!(
            !console_text_contrast_violations(&restored).is_empty(),
            "the console guard accepted a saturated hover surface no text colour clears"
        );
    }

    /// A stable FNV-1a digest over every bundled theme's public palette CSS.
    fn public_palette_digest() -> String {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for name in THEME_NAMES {
            let palette = public_palette(name, &PublicPaletteOverrides::default());
            for byte in public_palette_css(&palette).bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        format!("{hash:016x}")
    }

    #[test]
    fn every_bundled_theme_public_palette_digest_is_pinned() {
        assert_eq!(
            public_palette_digest(),
            "07d652d0ecdb1956",
            "the public palette output moved; the public palette is pinned unchanged"
        );
    }

    #[test]
    fn the_public_palette_digest_guard_rejects_a_moved_palette() {
        let baseline = public_palette_digest();
        let mut moved = public_palette(DEFAULT_THEME, &PublicPaletteOverrides::default());
        moved.page = "#000000".to_owned();
        let mut altered = 0xcbf2_9ce4_8422_2325_u64;
        for name in THEME_NAMES {
            let palette = if *name == DEFAULT_THEME {
                moved.clone()
            } else {
                public_palette(name, &PublicPaletteOverrides::default())
            };
            for byte in public_palette_css(&palette).bytes() {
                altered ^= u64::from(byte);
                altered = altered.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        assert_ne!(
            format!("{altered:016x}"),
            baseline,
            "the palette digest accepted a moved public colour"
        );
    }
}
