use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin,
    RichText, Stroke, TextStyle, ThemePreference, Ui, Vec2, Visuals,
};

use crate::state::settings::ThemeSetting;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub canvas: Color32,
    pub surface: Color32,
    pub surface_subtle: Color32,
    pub raised: Color32,
    pub sunken: Color32,
    pub well: Color32,
    pub input_bg: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub divider: Color32,
    /// WCAG 1.4.11 non-text control outline (>= 3:1 on surface and canvas).
    pub control_border: Color32,
    pub control_border_hover: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub accent_text: Color32,
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub selection: Color32,
    pub focus: Color32,
    pub chip_on_bg: Color32,
    pub chip_on_border: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub success_border: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub warning_border: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub danger_border: Color32,
    pub stripe: Color32,
    pub overlay_hover: Color32,
    pub overlay_pressed: Color32,
    pub accent_tint: Color32,
    // Phase 1 additive semantic tokens (4-zone shell / status badges).
    pub bg_canvas: Color32,
    pub bg_panel: Color32,
    pub bg_elevated: Color32,
    pub hairline: Color32,
    pub badge_signed_fg: Color32,
    pub badge_signed_bg: Color32,
    pub badge_signed_border: Color32,
    pub badge_unsigned_fg: Color32,
    pub badge_unsigned_bg: Color32,
    pub badge_unsigned_border: Color32,
    pub badge_orphan_fg: Color32,
    pub badge_orphan_bg: Color32,
    pub badge_orphan_border: Color32,
    pub badge_invalid_fg: Color32,
    pub badge_invalid_bg: Color32,
    pub badge_invalid_border: Color32,
    pub badge_protected_fg: Color32,
    pub badge_protected_bg: Color32,
    pub badge_protected_border: Color32,
}

pub const LIGHT: Tokens = Tokens {
    canvas: Color32::from_rgb(243, 245, 248),
    surface: Color32::from_rgb(255, 255, 255),
    surface_subtle: Color32::from_rgb(248, 250, 252),
    raised: Color32::from_rgb(255, 255, 255),
    sunken: Color32::from_rgb(234, 238, 244),
    well: Color32::from_rgb(244, 246, 250),
    input_bg: Color32::from_rgb(255, 255, 255),
    hover: Color32::from_rgb(241, 245, 250),
    pressed: Color32::from_rgb(230, 237, 246),
    border: Color32::from_rgb(221, 227, 236),
    border_strong: Color32::from_rgb(194, 204, 218),
    divider: Color32::from_rgb(235, 239, 245),
    control_border: Color32::from_rgb(124, 137, 155),
    control_border_hover: Color32::from_rgb(86, 99, 118),
    text: Color32::from_rgb(24, 33, 45),
    text_muted: Color32::from_rgb(73, 85, 101),
    text_faint: Color32::from_rgb(96, 109, 126),
    accent: Color32::from_rgb(15, 108, 189),
    accent_hover: Color32::from_rgb(12, 92, 163),
    accent_pressed: Color32::from_rgb(10, 78, 139),
    accent_text: Color32::from_rgb(11, 92, 171),
    accent_soft: Color32::from_rgb(232, 242, 252),
    accent_border: Color32::from_rgb(173, 207, 240),
    selection: Color32::from_rgb(232, 242, 253),
    focus: Color32::from_rgb(15, 108, 189),
    chip_on_bg: Color32::from_rgb(255, 255, 255),
    chip_on_border: Color32::from_rgb(130, 141, 157),
    success: Color32::from_rgb(26, 118, 58),
    success_soft: Color32::from_rgb(232, 245, 236),
    success_border: Color32::from_rgb(175, 220, 190),
    warning: Color32::from_rgb(138, 86, 0),
    warning_soft: Color32::from_rgb(254, 243, 218),
    warning_border: Color32::from_rgb(237, 203, 134),
    danger: Color32::from_rgb(180, 35, 24),
    danger_soft: Color32::from_rgb(253, 233, 231),
    danger_border: Color32::from_rgb(242, 184, 179),
    stripe: Color32::from_rgb(248, 250, 252),
    overlay_hover: Color32::from_rgba_unmultiplied_const(24, 33, 45, 14),
    overlay_pressed: Color32::from_rgba_unmultiplied_const(24, 33, 45, 26),
    accent_tint: Color32::from_rgba_unmultiplied_const(15, 108, 189, 28),
    bg_canvas: Color32::from_rgb(243, 245, 248),
    bg_panel: Color32::from_rgb(248, 250, 252),
    bg_elevated: Color32::from_rgb(255, 255, 255),
    hairline: Color32::from_rgb(221, 227, 236),
    badge_signed_fg: Color32::from_rgb(26, 118, 58),
    badge_signed_bg: Color32::from_rgb(232, 245, 236),
    badge_signed_border: Color32::from_rgb(175, 220, 190),
    badge_unsigned_fg: Color32::from_rgb(138, 86, 0),
    badge_unsigned_bg: Color32::from_rgb(254, 243, 218),
    badge_unsigned_border: Color32::from_rgb(237, 203, 134),
    badge_orphan_fg: Color32::from_rgb(138, 86, 0),
    badge_orphan_bg: Color32::from_rgb(254, 243, 218),
    badge_orphan_border: Color32::from_rgb(237, 203, 134),
    badge_invalid_fg: Color32::from_rgb(180, 35, 24),
    badge_invalid_bg: Color32::from_rgb(253, 233, 231),
    badge_invalid_border: Color32::from_rgb(242, 184, 179),
    badge_protected_fg: Color32::from_rgb(11, 92, 171),
    badge_protected_bg: Color32::from_rgb(232, 242, 252),
    badge_protected_border: Color32::from_rgb(173, 207, 240),
};

pub const DARK: Tokens = Tokens {
    canvas: Color32::from_rgb(17, 21, 27),
    surface: Color32::from_rgb(24, 30, 39),
    surface_subtle: Color32::from_rgb(30, 37, 49),
    raised: Color32::from_rgb(36, 44, 57),
    sunken: Color32::from_rgb(14, 18, 24),
    well: Color32::from_rgb(18, 23, 30),
    input_bg: Color32::from_rgb(21, 26, 34),
    hover: Color32::from_rgb(33, 41, 54),
    pressed: Color32::from_rgb(41, 51, 66),
    border: Color32::from_rgb(41, 50, 65),
    border_strong: Color32::from_rgb(58, 70, 89),
    divider: Color32::from_rgb(34, 42, 54),
    control_border: Color32::from_rgb(91, 107, 130),
    control_border_hover: Color32::from_rgb(122, 139, 163),
    text: Color32::from_rgb(233, 237, 243),
    text_muted: Color32::from_rgb(175, 185, 200),
    text_faint: Color32::from_rgb(151, 162, 179),
    accent: Color32::from_rgb(34, 102, 198),
    accent_hover: Color32::from_rgb(42, 114, 214),
    accent_pressed: Color32::from_rgb(26, 86, 172),
    accent_text: Color32::from_rgb(128, 183, 255),
    accent_soft: Color32::from_rgb(25, 45, 71),
    accent_border: Color32::from_rgb(54, 96, 150),
    selection: Color32::from_rgb(29, 51, 78),
    focus: Color32::from_rgb(107, 173, 255),
    chip_on_bg: Color32::from_rgb(35, 44, 57),
    chip_on_border: Color32::from_rgb(104, 118, 138),
    success: Color32::from_rgb(110, 204, 144),
    success_soft: Color32::from_rgb(21, 47, 34),
    success_border: Color32::from_rgb(40, 92, 65),
    warning: Color32::from_rgb(235, 185, 92),
    warning_soft: Color32::from_rgb(53, 41, 17),
    warning_border: Color32::from_rgb(104, 78, 30),
    danger: Color32::from_rgb(244, 135, 135),
    danger_soft: Color32::from_rgb(61, 28, 31),
    danger_border: Color32::from_rgb(118, 51, 56),
    stripe: Color32::from_rgb(30, 37, 49),
    overlay_hover: Color32::from_rgba_unmultiplied_const(255, 255, 255, 16),
    overlay_pressed: Color32::from_rgba_unmultiplied_const(255, 255, 255, 28),
    accent_tint: Color32::from_rgba_unmultiplied_const(34, 102, 198, 56),
    bg_canvas: Color32::from_rgb(17, 21, 27),
    bg_panel: Color32::from_rgb(21, 26, 34),
    bg_elevated: Color32::from_rgb(24, 30, 39),
    hairline: Color32::from_rgb(41, 50, 65),
    badge_signed_fg: Color32::from_rgb(110, 204, 144),
    badge_signed_bg: Color32::from_rgb(21, 47, 34),
    badge_signed_border: Color32::from_rgb(40, 92, 65),
    badge_unsigned_fg: Color32::from_rgb(235, 185, 92),
    badge_unsigned_bg: Color32::from_rgb(53, 41, 17),
    badge_unsigned_border: Color32::from_rgb(104, 78, 30),
    badge_orphan_fg: Color32::from_rgb(235, 185, 92),
    badge_orphan_bg: Color32::from_rgb(53, 41, 17),
    badge_orphan_border: Color32::from_rgb(104, 78, 30),
    badge_invalid_fg: Color32::from_rgb(244, 135, 135),
    badge_invalid_bg: Color32::from_rgb(61, 28, 31),
    badge_invalid_border: Color32::from_rgb(118, 51, 56),
    badge_protected_fg: Color32::from_rgb(128, 183, 255),
    badge_protected_bg: Color32::from_rgb(25, 45, 71),
    badge_protected_border: Color32::from_rgb(54, 96, 150),
};

#[derive(Clone, Copy)]
struct IconTint {
    background: Color32,
    foreground: Color32,
}

/// Muted category tones for metadata pills.
///
/// Deliberately outside the status tones: a startup source or scope says what
/// an entry *is*, not whether it is healthy, so it must never borrow
/// success/warning/danger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillTone {
    Quiet,
    Accent,
}

/// Fill and text for a [`PillTone`], both taken from the active palette.
pub fn pill(tokens: &Tokens, tone: PillTone) -> (Color32, Color32) {
    match tone {
        PillTone::Quiet => (tokens.sunken, tokens.text_muted),
        PillTone::Accent => (tokens.accent_soft, tokens.accent_text),
    }
}

const ICON_TINTS_LIGHT: [IconTint; 8] = [
    IconTint {
        background: Color32::from_rgb(227, 238, 250),
        foreground: Color32::from_rgb(29, 78, 122),
    },
    IconTint {
        background: Color32::from_rgb(224, 241, 238),
        foreground: Color32::from_rgb(20, 88, 79),
    },
    IconTint {
        background: Color32::from_rgb(230, 242, 226),
        foreground: Color32::from_rgb(44, 91, 34),
    },
    IconTint {
        background: Color32::from_rgb(247, 238, 220),
        foreground: Color32::from_rgb(107, 74, 16),
    },
    IconTint {
        background: Color32::from_rgb(248, 231, 233),
        foreground: Color32::from_rgb(122, 47, 59),
    },
    IconTint {
        background: Color32::from_rgb(237, 232, 247),
        foreground: Color32::from_rgb(74, 58, 120),
    },
    IconTint {
        background: Color32::from_rgb(232, 237, 244),
        foreground: Color32::from_rgb(51, 70, 92),
    },
    IconTint {
        background: Color32::from_rgb(242, 236, 227),
        foreground: Color32::from_rgb(90, 74, 51),
    },
];

const ICON_TINTS_DARK: [IconTint; 8] = [
    IconTint {
        background: Color32::from_rgb(30, 52, 74),
        foreground: Color32::from_rgb(168, 205, 239),
    },
    IconTint {
        background: Color32::from_rgb(24, 58, 54),
        foreground: Color32::from_rgb(143, 212, 200),
    },
    IconTint {
        background: Color32::from_rgb(35, 58, 36),
        foreground: Color32::from_rgb(168, 210, 161),
    },
    IconTint {
        background: Color32::from_rgb(58, 47, 27),
        foreground: Color32::from_rgb(226, 196, 142),
    },
    IconTint {
        background: Color32::from_rgb(61, 36, 41),
        foreground: Color32::from_rgb(235, 166, 175),
    },
    IconTint {
        background: Color32::from_rgb(46, 39, 69),
        foreground: Color32::from_rgb(193, 178, 232),
    },
    IconTint {
        background: Color32::from_rgb(35, 47, 61),
        foreground: Color32::from_rgb(174, 194, 216),
    },
    IconTint {
        background: Color32::from_rgb(51, 44, 35),
        foreground: Color32::from_rgb(214, 195, 165),
    },
];

/// Deterministic, low-saturation fallback tile colors for a display name.
pub fn icon_tint(dark: bool, name: &str) -> (Color32, Color32) {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let palette = if dark {
        &ICON_TINTS_DARK
    } else {
        &ICON_TINTS_LIGHT
    };
    let tint = palette[(hash % palette.len() as u64) as usize];
    (tint.background, tint.foreground)
}

/// Surface and label pair for one treemap category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreemapTint {
    pub background: Color32,
    pub border: Color32,
    pub foreground: Color32,
}

/// Registry, MSI, Store, game launchers, package managers, orphaned, other.
pub const TREEMAP_LIGHT: [TreemapTint; 7] = [
    TreemapTint {
        background: Color32::from_rgb(222, 236, 251),
        border: Color32::from_rgb(176, 206, 238),
        foreground: Color32::from_rgb(22, 68, 112),
    },
    TreemapTint {
        background: Color32::from_rgb(218, 240, 236),
        border: Color32::from_rgb(166, 210, 202),
        foreground: Color32::from_rgb(16, 82, 73),
    },
    TreemapTint {
        background: Color32::from_rgb(225, 241, 222),
        border: Color32::from_rgb(178, 212, 172),
        foreground: Color32::from_rgb(36, 84, 28),
    },
    TreemapTint {
        background: Color32::from_rgb(248, 236, 214),
        border: Color32::from_rgb(222, 194, 146),
        foreground: Color32::from_rgb(104, 68, 10),
    },
    TreemapTint {
        background: Color32::from_rgb(234, 228, 248),
        border: Color32::from_rgb(196, 184, 226),
        foreground: Color32::from_rgb(68, 52, 116),
    },
    TreemapTint {
        background: Color32::from_rgb(249, 229, 232),
        border: Color32::from_rgb(226, 180, 188),
        foreground: Color32::from_rgb(122, 38, 52),
    },
    TreemapTint {
        background: Color32::from_rgb(234, 238, 244),
        border: Color32::from_rgb(198, 206, 218),
        foreground: Color32::from_rgb(52, 67, 86),
    },
];

pub const TREEMAP_DARK: [TreemapTint; 7] = [
    TreemapTint {
        background: Color32::from_rgb(28, 50, 74),
        border: Color32::from_rgb(46, 78, 112),
        foreground: Color32::from_rgb(174, 210, 244),
    },
    TreemapTint {
        background: Color32::from_rgb(22, 56, 54),
        border: Color32::from_rgb(38, 88, 84),
        foreground: Color32::from_rgb(148, 216, 206),
    },
    TreemapTint {
        background: Color32::from_rgb(31, 56, 36),
        border: Color32::from_rgb(50, 88, 58),
        foreground: Color32::from_rgb(170, 214, 165),
    },
    TreemapTint {
        background: Color32::from_rgb(58, 46, 24),
        border: Color32::from_rgb(92, 74, 40),
        foreground: Color32::from_rgb(232, 200, 142),
    },
    TreemapTint {
        background: Color32::from_rgb(44, 37, 68),
        border: Color32::from_rgb(72, 60, 108),
        foreground: Color32::from_rgb(198, 184, 238),
    },
    TreemapTint {
        background: Color32::from_rgb(62, 34, 40),
        border: Color32::from_rgb(98, 54, 64),
        foreground: Color32::from_rgb(238, 170, 178),
    },
    TreemapTint {
        background: Color32::from_rgb(34, 42, 54),
        border: Color32::from_rgb(56, 68, 86),
        foreground: Color32::from_rgb(176, 190, 208),
    },
];

pub fn treemap_tints(dark: bool) -> &'static [TreemapTint; 7] {
    if dark {
        &TREEMAP_DARK
    } else {
        &TREEMAP_LIGHT
    }
}

/// Lifts a tile fill without washing out the label.
pub fn treemap_hover(dark: bool, fill: Color32) -> Color32 {
    if dark {
        fill.lerp_to_gamma(Color32::WHITE, 0.08)
    } else {
        fill.lerp_to_gamma(Color32::BLACK, 0.06)
    }
}

pub fn tokens(ui: &Ui) -> &'static Tokens {
    tokens_for(ui.visuals().dark_mode)
}

pub fn tokens_for(dark: bool) -> &'static Tokens {
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn semibold_family() -> FontFamily {
    // Called for every visible row and pill, so the name must not be rebuilt:
    // `Arc::from("semibold")` allocates a fresh string on each call.
    static SEMIBOLD: std::sync::OnceLock<FontFamily> = std::sync::OnceLock::new();
    SEMIBOLD
        .get_or_init(|| FontFamily::Name(Arc::from("semibold")))
        .clone()
}

pub fn semibold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, semibold_family()))
}

/// Applies the theme preference and the matching token palette.
///
/// The palette is re-applied whenever the resolved appearance changes so that
/// `System` follows live OS theme changes.
pub fn apply(
    ctx: &Context,
    theme: ThemeSetting,
    last_theme: &mut Option<ThemeSetting>,
    last_dark: &mut Option<bool>,
) {
    if *last_theme != Some(theme) {
        ctx.set_theme(match theme {
            ThemeSetting::System => ThemePreference::System,
            ThemeSetting::Light => ThemePreference::Light,
            ThemeSetting::Dark => ThemePreference::Dark,
        });
        *last_theme = Some(theme);
    }

    let dark = match theme {
        ThemeSetting::Light => false,
        ThemeSetting::Dark => true,
        ThemeSetting::System => ctx.style_of(ctx.theme()).visuals.dark_mode,
    };

    if *last_dark != Some(dark) {
        let active_theme = ctx.theme();
        let mut style = (*ctx.style_of(active_theme)).clone();
        style.visuals = palette(dark);
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
        style.spacing.interact_size = Vec2::new(32.0, 24.0);
        style.spacing.window_margin = Margin::same(12);
        style.spacing.menu_margin = Margin::same(8);
        style.spacing.indent = 14.0;
        style.spacing.combo_width = 82.0;
        style.spacing.text_edit_width = 340.0;
        style.spacing.icon_width = 16.0;
        style.spacing.icon_width_inner = 8.0;
        style.spacing.icon_spacing = 4.0;
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::new(16.0, semibold_family()));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(11.5, FontFamily::Monospace),
        );
        // egui 0.35 debug rect-change warnings false-positive on virtualized
        // rows and shifted conditional layouts (emilk/egui#8092). Re-apply on
        // every theme rebuild so a Light/Dark switch cannot restore it.
        #[cfg(debug_assertions)]
        {
            style.debug.warn_if_rect_changes_id = false;
        }
        ctx.set_style_of(active_theme, style);
        *last_dark = Some(dark);
    }
}

/// Loads Segoe UI and a monospace face once, at startup.
///
/// Missing files are not fatal: egui's bundled fonts stay in each family as
/// fallback, including non-Latin coverage for headings.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    let regular = load_first(&["segoeui.ttf"]);
    let semibold = load_first(&["seguisb.ttf", "segoeuib.ttf"]);
    let mono = load_first(&["CascadiaMono.ttf", "consola.ttf"]);

    if let Some(data) = regular {
        fonts.font_data.insert(
            "rbu-segoe-ui".to_owned(),
            Arc::new(FontData::from_owned(data)),
        );
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "rbu-segoe-ui".to_owned());
    }

    if let Some(data) = mono {
        fonts
            .font_data
            .insert("rbu-mono".to_owned(), Arc::new(FontData::from_owned(data)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "rbu-mono".to_owned());
    }

    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut semibold_chain = Vec::new();
    if let Some(data) = semibold {
        fonts.font_data.insert(
            "rbu-segoe-ui-semibold".to_owned(),
            Arc::new(FontData::from_owned(data)),
        );
        semibold_chain.push("rbu-segoe-ui-semibold".to_owned());
    }
    if fonts.font_data.contains_key("rbu-segoe-ui") {
        semibold_chain.push("rbu-segoe-ui".to_owned());
    }
    semibold_chain.extend(fallback);
    fonts.families.insert(semibold_family(), semibold_chain);

    ctx.set_fonts(fonts);
}

fn load_first(names: &[&str]) -> Option<Vec<u8>> {
    for directory in font_directories() {
        for name in names {
            let path = directory.join(name);
            match fs::read(&path) {
                Ok(data) if !data.is_empty() => return Some(data),
                _ => {}
            }
        }
    }
    None
}

fn font_directories() -> Vec<PathBuf> {
    let mut directories = Vec::new();
    if let Some(windir) = std::env::var_os("WINDIR") {
        directories.push(PathBuf::from(windir).join("Fonts"));
    } else {
        directories.push(PathBuf::from(r"C:\Windows\Fonts"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        directories.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    directories
}

fn palette(dark: bool) -> Visuals {
    let tokens = tokens_for(dark);
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.dark_mode = dark;
    visuals.panel_fill = tokens.canvas;
    visuals.window_fill = tokens.surface;
    visuals.faint_bg_color = tokens.stripe;
    visuals.extreme_bg_color = tokens.sunken;
    visuals.override_text_color = Some(tokens.text);
    visuals.weak_text_color = Some(tokens.text_muted);
    visuals.selection.bg_fill = tokens.selection;
    visuals.selection.stroke = Stroke::new(1.0, tokens.focus);
    visuals.hyperlink_color = tokens.accent_text;
    visuals.warn_fg_color = tokens.warning;
    visuals.error_fg_color = tokens.danger;
    visuals.window_stroke = Stroke::new(1.0, tokens.border);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(6);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 96 } else { 36 }),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 80 } else { 28 }),
    };

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = tokens.surface;
    widgets.noninteractive.weak_bg_fill = tokens.surface;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, tokens.border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, tokens.text);
    widgets.noninteractive.corner_radius = CornerRadius::same(4);
    widgets.noninteractive.expansion = 0.0;

    widgets.inactive.bg_fill = tokens.surface;
    widgets.inactive.weak_bg_fill = tokens.surface;
    widgets.inactive.bg_stroke = Stroke::new(1.0, tokens.border);
    widgets.inactive.fg_stroke = Stroke::new(1.0, tokens.text);
    widgets.inactive.corner_radius = CornerRadius::same(4);
    widgets.inactive.expansion = 0.0;

    widgets.hovered.bg_fill = tokens.hover;
    widgets.hovered.weak_bg_fill = tokens.hover;
    widgets.hovered.bg_stroke = Stroke::new(1.0, tokens.border_strong);
    widgets.hovered.fg_stroke = Stroke::new(1.0, tokens.text);
    widgets.hovered.corner_radius = CornerRadius::same(4);
    widgets.hovered.expansion = 0.0;

    widgets.active.bg_fill = tokens.pressed;
    widgets.active.weak_bg_fill = tokens.pressed;
    widgets.active.bg_stroke = Stroke::new(1.0, tokens.border_strong);
    widgets.active.fg_stroke = Stroke::new(1.0, tokens.text);
    widgets.active.corner_radius = CornerRadius::same(4);
    widgets.active.expansion = 0.0;

    widgets.open.bg_fill = tokens.raised;
    widgets.open.weak_bg_fill = tokens.raised;
    widgets.open.bg_stroke = Stroke::new(1.0, tokens.border);
    widgets.open.fg_stroke = Stroke::new(1.0, tokens.text);
    widgets.open.corner_radius = CornerRadius::same(4);
    widgets.open.expansion = 0.0;

    visuals
}

pub fn accent(ui: &Ui) -> Color32 {
    tokens(ui).accent_text
}

pub fn accent_fill(ui: &Ui) -> Color32 {
    tokens(ui).accent
}

pub fn success(ui: &Ui) -> Color32 {
    tokens(ui).success
}

pub fn warning(ui: &Ui) -> Color32 {
    tokens(ui).warning
}

pub fn danger(ui: &Ui) -> Color32 {
    tokens(ui).danger
}

pub fn muted(ui: &Ui) -> Color32 {
    tokens(ui).text_muted
}

pub fn faint(ui: &Ui) -> Color32 {
    tokens(ui).text_faint
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(value: u8) -> f32 {
        let value = f32::from(value) / 255.0;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(color: Color32) -> f32 {
        0.212_6 * channel(color.r()) + 0.715_2 * channel(color.g()) + 0.072_2 * channel(color.b())
    }

    fn contrast(first: Color32, second: Color32) -> f32 {
        let first = luminance(first);
        let second = luminance(second);
        let (light, dark) = if first > second {
            (first, second)
        } else {
            (second, first)
        };
        (light + 0.05) / (dark + 0.05)
    }

    fn assert_contrast(first: Color32, second: Color32, minimum: f32, label: &str) {
        let ratio = contrast(first, second);
        assert!(
            ratio >= minimum,
            "{label}: contrast {ratio:.2} is below {minimum:.1}"
        );
    }

    fn over(foreground: Color32, background: Color32) -> Color32 {
        let [red, green, blue, alpha] = foreground.to_srgba_unmultiplied();
        let alpha = f32::from(alpha) / 255.0;
        let mix = |foreground: u8, background: u8| {
            (f32::from(foreground) * alpha + f32::from(background) * (1.0 - alpha)).round() as u8
        };
        Color32::from_rgb(
            mix(red, background.r()),
            mix(green, background.g()),
            mix(blue, background.b()),
        )
    }

    fn tinted(color: Color32, alpha: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
    }

    #[test]
    fn light_palette_meets_contrast_targets() {
        for background in [LIGHT.canvas, LIGHT.surface] {
            assert_contrast(LIGHT.text, background, 4.5, "light text");
            assert_contrast(LIGHT.text_muted, background, 4.5, "light muted");
            assert_contrast(LIGHT.text_faint, background, 4.5, "light faint");
        }
        assert_contrast(LIGHT.accent_text, LIGHT.surface, 4.5, "light accent");
        assert_contrast(Color32::WHITE, LIGHT.accent, 4.5, "light on accent");
        assert_contrast(
            Color32::WHITE,
            LIGHT.accent_hover,
            4.5,
            "light on accent hover",
        );
        assert_contrast(LIGHT.success, LIGHT.success_soft, 4.5, "light success");
        assert_contrast(LIGHT.warning, LIGHT.warning_soft, 4.5, "light warning");
        assert_contrast(LIGHT.danger, LIGHT.danger_soft, 4.5, "light danger");
        assert_contrast(LIGHT.focus, LIGHT.canvas, 3.0, "light focus");
        // WCAG 1.4.11: control outlines stay perceivable on both elevations.
        for background in [LIGHT.surface, LIGHT.canvas] {
            assert_contrast(
                LIGHT.control_border,
                background,
                3.0,
                "light control border",
            );
        }
        // Faint captions also sit inside recessed wells and the status bar.
        for background in [LIGHT.sunken, LIGHT.well] {
            assert_contrast(LIGHT.text_faint, background, 4.5, "light faint recessed");
        }
    }

    #[test]
    fn dark_palette_meets_contrast_targets() {
        for background in [DARK.canvas, DARK.surface] {
            assert_contrast(DARK.text, background, 4.5, "dark text");
            assert_contrast(DARK.text_muted, background, 4.5, "dark muted");
            assert_contrast(DARK.text_faint, background, 4.5, "dark faint");
        }
        assert_contrast(DARK.accent_text, DARK.surface, 4.5, "dark accent");
        assert_contrast(Color32::WHITE, DARK.accent, 4.5, "dark on accent");
        assert_contrast(
            Color32::WHITE,
            DARK.accent_hover,
            4.5,
            "dark on accent hover",
        );
        assert_contrast(DARK.success, DARK.success_soft, 4.5, "dark success");
        assert_contrast(DARK.warning, DARK.warning_soft, 4.5, "dark warning");
        assert_contrast(DARK.danger, DARK.danger_soft, 4.5, "dark danger");
        assert_contrast(DARK.focus, DARK.canvas, 3.0, "dark focus");
        for background in [DARK.surface, DARK.canvas] {
            assert_contrast(DARK.control_border, background, 3.0, "dark control border");
        }
        for background in [DARK.sunken, DARK.well] {
            assert_contrast(DARK.text_faint, background, 4.5, "dark faint recessed");
        }
    }

    #[test]
    fn icon_tints_meet_contrast_targets() {
        for (dark, palette) in [(false, &ICON_TINTS_LIGHT), (true, &ICON_TINTS_DARK)] {
            let label = if dark { "dark" } else { "light" };
            for tint in palette {
                assert_contrast(
                    tint.foreground,
                    tint.background,
                    4.5,
                    &format!("{label} icon tint"),
                );
            }
        }
    }

    #[test]
    fn treemap_tints_meet_contrast_targets() {
        for (dark, palette) in [(false, &TREEMAP_LIGHT), (true, &TREEMAP_DARK)] {
            let label = if dark { "dark" } else { "light" };
            for tint in palette {
                assert_contrast(
                    tint.foreground,
                    tint.background,
                    4.5,
                    &format!("{label} treemap tile"),
                );
                assert_contrast(
                    tint.foreground,
                    treemap_hover(dark, tint.background),
                    4.5,
                    &format!("{label} treemap hover"),
                );
            }
        }
    }

    #[test]
    fn startup_cell_text_meets_contrast_targets() {
        for (palette, label) in [(&LIGHT, "light"), (&DARK, "dark")] {
            // Startup Source, Scope and Status cells are plain text now, so the
            // exception-only badge rule leaves no tone palette to check here.
            // Disabled startup rows swap the tinted icon for this flat tile.
            assert_contrast(
                palette.text_muted,
                palette.sunken,
                4.5,
                &format!("{label} disabled startup icon"),
            );
            // The `Disabled` status label and command cells stay faint/muted
            // across the row's fills, so those pairs must stay readable too.
            assert_contrast(
                palette.text_faint,
                palette.surface,
                4.5,
                &format!("{label} disabled startup status"),
            );
            assert_contrast(
                palette.text_faint,
                palette.hover,
                4.5,
                &format!("{label} disabled startup status hover"),
            );
            for fill in [
                palette.canvas,
                palette.surface,
                palette.hover,
                palette.pressed,
            ] {
                assert_contrast(
                    palette.text_muted,
                    fill,
                    4.5,
                    &format!("{label} startup row text"),
                );
            }
            // The status dot is a non-text cue; the label always carries the
            // state, so only 3:1 is required of the dot against the surface.
            assert_contrast(
                palette.success,
                palette.surface,
                3.0,
                &format!("{label} startup enabled dot"),
            );
        }
    }

    #[test]
    fn icon_tint_is_deterministic() {
        assert_eq!(icon_tint(false, "Spotify"), icon_tint(false, "Spotify"));
        assert_eq!(icon_tint(true, "Spotify"), icon_tint(true, "Spotify"));
        let samples = ["A", "7", "Steam", "Microsoft Edge"];
        let first = samples.map(|name| icon_tint(false, name));
        assert!(first.windows(2).any(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn translucent_fills_keep_text_readable() {
        for background in [LIGHT.canvas, LIGHT.surface] {
            let accent = over(LIGHT.accent_tint, background);
            assert_contrast(LIGHT.accent_text, accent, 4.5, "light accent tint");
            let divider = over(LIGHT.divider, background);
            assert!(
                contrast(divider, background) > 1.03,
                "light divider invisible"
            );
        }
        for background in [DARK.canvas, DARK.surface] {
            let accent = over(DARK.accent_tint, background);
            assert_contrast(DARK.accent_text, accent, 4.5, "dark accent tint");
            let divider = over(DARK.divider, background);
            assert!(
                contrast(divider, background) > 1.03,
                "dark divider invisible"
            );
        }
        for (background, alpha, tones) in [
            (
                LIGHT.canvas,
                16,
                [LIGHT.success, LIGHT.warning, LIGHT.danger],
            ),
            (
                LIGHT.surface,
                16,
                [LIGHT.success, LIGHT.warning, LIGHT.danger],
            ),
            (DARK.canvas, 44, [DARK.success, DARK.warning, DARK.danger]),
            (DARK.surface, 44, [DARK.success, DARK.warning, DARK.danger]),
        ] {
            for tone in tones {
                let fill = over(tinted(tone, alpha), background);
                assert_contrast(tone, fill, 4.5, "badge tint");
            }
        }
    }

    /// States the curated table above does not cover: a selected row, the
    /// selection rail, control outlines on their own fills, and the translucent
    /// danger tints every destructive control composites over its parent.
    #[test]
    fn interactive_states_meet_contrast_targets() {
        for (palette, label) in [(&LIGHT, "light"), (&DARK, "dark")] {
            // Selected rows keep neutral and faint text.
            for color in [palette.text, palette.text_muted, palette.text_faint] {
                assert_contrast(
                    color,
                    palette.selection,
                    4.5,
                    &format!("{label} selected row text"),
                );
            }
            // The 3px selection rail is the only non-text cue left in the table.
            assert_contrast(
                palette.accent_text,
                palette.selection,
                3.0,
                &format!("{label} selection rail"),
            );
            // Control outlines that sit on a fill other than surface/canvas.
            assert_contrast(
                palette.control_border,
                palette.input_bg,
                3.0,
                &format!("{label} search field outline"),
            );
            assert_contrast(
                palette.chip_on_border,
                palette.chip_on_bg,
                3.0,
                &format!("{label} active chip outline"),
            );
            // Danger buttons: translucent tint over the card and over the canvas.
            for background in [palette.surface, palette.canvas] {
                for alpha in [28, 36, 44] {
                    let fill = over(tinted(palette.danger, alpha), background);
                    assert_contrast(
                        palette.danger,
                        fill,
                        4.5,
                        &format!(
                            "{label} danger button {alpha} over {}",
                            describe(background)
                        ),
                    );
                }
            }
            // Danger ghost actions sit on a selected startup row.
            for alpha in [22, 26] {
                let fill = over(tinted(palette.danger, alpha), palette.selection);
                assert_contrast(
                    palette.danger,
                    fill,
                    4.5,
                    &format!("{label} danger ghost {alpha}"),
                );
            }
        }
    }

    fn describe(color: Color32) -> String {
        format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
    }

    #[test]
    fn apply_pushes_theme_to_context() {
        let ctx = Context::default();
        let mut applied_theme = None;
        let mut applied_dark = None;

        apply(
            &ctx,
            ThemeSetting::Dark,
            &mut applied_theme,
            &mut applied_dark,
        );
        assert_eq!(applied_theme, Some(ThemeSetting::Dark));
        assert_eq!(applied_dark, Some(true));
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        assert!(ctx.style_of(egui::Theme::Dark).visuals.dark_mode);
        #[cfg(debug_assertions)]
        assert!(
            !ctx.style_of(egui::Theme::Dark)
                .debug
                .warn_if_rect_changes_id
        );

        apply(
            &ctx,
            ThemeSetting::Light,
            &mut applied_theme,
            &mut applied_dark,
        );
        assert_eq!(applied_dark, Some(false));
        assert_eq!(ctx.theme(), egui::Theme::Light);
        assert!(!ctx.style_of(egui::Theme::Light).visuals.dark_mode);
        #[cfg(debug_assertions)]
        assert!(
            !ctx.style_of(egui::Theme::Light)
                .debug
                .warn_if_rect_changes_id
        );
    }

    #[test]
    fn phase1_surface_aliases_and_panel_tier() {
        for (dark, palette) in [(false, &LIGHT), (true, &DARK)] {
            let label = if dark { "dark" } else { "light" };
            assert_eq!(palette.bg_canvas, palette.canvas, "{label} bg_canvas");
            assert_eq!(palette.bg_elevated, palette.surface, "{label} bg_elevated");
            assert_eq!(palette.hairline, palette.border, "{label} hairline");
            assert_ne!(palette.bg_panel, palette.bg_canvas, "{label} panel tier");
            assert_ne!(palette.bg_panel, palette.bg_elevated, "{label} panel tier");
            assert_contrast(
                palette.text_muted,
                palette.bg_panel,
                4.5,
                &format!("{label} muted on panel"),
            );
            assert_contrast(
                palette.text_faint,
                palette.bg_panel,
                4.5,
                &format!("{label} faint on panel"),
            );
        }
        assert_eq!(LIGHT.bg_panel, Color32::from_rgb(248, 250, 252));
        assert_eq!(DARK.bg_panel, Color32::from_rgb(21, 26, 34));
    }

    #[test]
    fn phase1_status_badges_meet_contrast() {
        for (dark, palette) in [(false, &LIGHT), (true, &DARK)] {
            let label = if dark { "dark" } else { "light" };
            for (name, fg, bg, border) in [
                (
                    "signed",
                    palette.badge_signed_fg,
                    palette.badge_signed_bg,
                    palette.badge_signed_border,
                ),
                (
                    "unsigned",
                    palette.badge_unsigned_fg,
                    palette.badge_unsigned_bg,
                    palette.badge_unsigned_border,
                ),
                (
                    "orphan",
                    palette.badge_orphan_fg,
                    palette.badge_orphan_bg,
                    palette.badge_orphan_border,
                ),
                (
                    "invalid",
                    palette.badge_invalid_fg,
                    palette.badge_invalid_bg,
                    palette.badge_invalid_border,
                ),
                (
                    "protected",
                    palette.badge_protected_fg,
                    palette.badge_protected_bg,
                    palette.badge_protected_border,
                ),
            ] {
                assert_contrast(fg, bg, 4.5, &format!("{label} {name} fg/bg"));
                assert_ne!(border, bg, "{label} {name} border");
            }
        }
    }
}
