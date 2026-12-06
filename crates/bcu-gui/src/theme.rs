use egui::{Color32, Context, ThemePreference, Visuals};

use crate::state::settings::ThemeSetting;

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

    let dark = ctx.style_of(ctx.theme()).visuals.dark_mode;
    if *last_dark != Some(dark) {
        ctx.set_visuals(palette(dark));
        *last_dark = Some(dark);
    }
}

fn palette(dark: bool) -> Visuals {
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    if dark {
        visuals.panel_fill = Color32::from_rgb(20, 24, 30);
        visuals.window_fill = Color32::from_rgb(27, 32, 40);
        visuals.faint_bg_color = Color32::from_rgb(35, 42, 52);
        visuals.extreme_bg_color = Color32::from_rgb(12, 15, 20);
        visuals.override_text_color = Some(Color32::from_rgb(230, 234, 240));
        visuals.selection.bg_fill = Color32::from_rgb(46, 74, 107);
        visuals.hyperlink_color = Color32::from_rgb(143, 179, 224);
        visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(53, 64, 77);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(38, 46, 57);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(49, 60, 74);
        visuals.widgets.active.bg_fill = Color32::from_rgb(63, 83, 107);
    } else {
        visuals.panel_fill = Color32::from_rgb(244, 246, 248);
        visuals.window_fill = Color32::from_rgb(250, 251, 252);
        visuals.faint_bg_color = Color32::from_rgb(238, 241, 244);
        visuals.extreme_bg_color = Color32::from_rgb(255, 255, 255);
        visuals.override_text_color = Some(Color32::from_rgb(28, 36, 48));
        visuals.selection.bg_fill = Color32::from_rgb(216, 229, 245);
        visuals.hyperlink_color = Color32::from_rgb(49, 91, 143);
        visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(211, 218, 227);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(238, 242, 246);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(226, 234, 243);
        visuals.widgets.active.bg_fill = Color32::from_rgb(207, 221, 237);
    }
    visuals
}

pub fn accent(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(143, 179, 224)
    } else {
        Color32::from_rgb(62, 102, 153)
    }
}

pub fn success(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(145, 196, 158)
    } else {
        Color32::from_rgb(56, 122, 73)
    }
}

pub fn warning(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(226, 190, 121)
    } else {
        Color32::from_rgb(142, 102, 27)
    }
}

pub fn danger(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(222, 137, 137)
    } else {
        Color32::from_rgb(159, 64, 64)
    }
}

pub fn muted(ui: &egui::Ui) -> Color32 {
    ui.visuals().weak_text_color()
}
