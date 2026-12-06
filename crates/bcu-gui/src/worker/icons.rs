use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use bcu_core::AppEntry;
use bcu_win32::{IconImage, Win32IconExtractor};
use egui::{Context, TextureHandle, TextureOptions};

pub enum IconRequest {
    Load { app_id: String, spec: String },
    Shutdown,
}

pub enum IconResult {
    Loaded { app_id: String, image: IconImage },
    Failed { app_id: String, message: String },
}

pub struct IconService {
    pub requests: Sender<IconRequest>,
    pub results: Receiver<IconResult>,
}

impl IconService {
    pub fn spawn(ctx: Context) -> Self {
        let (request_tx, request_rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        thread::spawn(move || {
            let extractor = Win32IconExtractor::new();
            let mut cache: HashMap<String, Result<IconImage, String>> = HashMap::new();
            while let Ok(request) = request_rx.recv() {
                let IconRequest::Load { app_id, spec } = request else {
                    break;
                };
                let result = cache.entry(spec.clone()).or_insert_with(|| {
                    extractor
                        .extract_display_icon(&spec)
                        .map_err(|error| error.to_string())
                });
                let sent = match result {
                    Ok(image) => result_tx.send(IconResult::Loaded {
                        app_id,
                        image: image.clone(),
                    }),
                    Err(message) => result_tx.send(IconResult::Failed {
                        app_id,
                        message: message.clone(),
                    }),
                };
                if sent.is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            requests: request_tx,
            results: result_rx,
        }
    }
}

enum IconSlot {
    Ready(TextureHandle),
    Failed,
}

#[derive(Default)]
pub struct IconCache {
    slots: HashMap<String, IconSlot>,
    pending: std::collections::HashSet<String>,
}

impl IconCache {
    pub fn clear(&mut self) {
        self.slots.clear();
        self.pending.clear();
    }

    pub fn texture(&self, app_id: &str) -> Option<&TextureHandle> {
        match self.slots.get(app_id) {
            Some(IconSlot::Ready(texture)) => Some(texture),
            _ => None,
        }
    }

    pub fn request(&mut self, app: &AppEntry, requests: &Sender<IconRequest>) {
        if self.slots.contains_key(&app.id) || self.pending.contains(&app.id) {
            return;
        }
        let Some(spec) = icon_spec_for(app) else {
            self.slots.insert(app.id.clone(), IconSlot::Failed);
            return;
        };
        self.pending.insert(app.id.clone());
        if requests
            .send(IconRequest::Load {
                app_id: app.id.clone(),
                spec,
            })
            .is_err()
        {
            self.pending.remove(&app.id);
        }
    }

    pub fn handle_result(&mut self, ctx: &Context, result: IconResult) {
        match result {
            IconResult::Loaded { app_id, image } => {
                self.pending.remove(&app_id);
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [image.width as usize, image.height as usize],
                    &image.rgba,
                );
                let texture =
                    ctx.load_texture(format!("app-icon:{app_id}"), color, TextureOptions::LINEAR);
                self.slots.insert(app_id, IconSlot::Ready(texture));
            }
            IconResult::Failed { app_id, .. } => {
                self.pending.remove(&app_id);
                self.slots.insert(app_id, IconSlot::Failed);
            }
        }
    }
}

/// DisplayIcon first, then the uninstaller executable for registry entries.
pub fn icon_spec_for(app: &AppEntry) -> Option<String> {
    if let Some(display_icon) = app
        .display_icon
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(display_icon.to_owned());
    }

    let raw = app
        .uninstall_string
        .as_deref()
        .or(app.quiet_uninstall_string.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    let program = first_program(raw)?;
    let name = Path::new(&program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if matches!(name.as_str(), "msiexec.exe" | "cmd.exe" | "rundll32.exe") {
        return None;
    }
    Some(program)
}

fn first_program(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let program = rest[..end].trim();
        return (!program.is_empty()).then(|| program.to_owned());
    }

    let lower = trimmed.to_ascii_lowercase();
    if let Some(position) = lower.find(".exe") {
        let end = position + 4;
        let program = trimmed[..end].trim();
        if !program.is_empty() {
            return Some(program.to_owned());
        }
    }
    if let Some(position) = lower.find(".ico") {
        let end = position + 4;
        let program = trimmed[..end].trim();
        if !program.is_empty() {
            return Some(program.to_owned());
        }
    }
    let token = trimmed.split_whitespace().next()?;
    (!token.is_empty()).then(|| token.to_owned())
}

#[cfg(test)]
mod tests {
    use super::icon_spec_for;
    use bcu_core::{AppEntry, AppSource};

    fn registry_app(uninstall: Option<&str>) -> AppEntry {
        let mut app = AppEntry::new("reg:x", "App", AppSource::Registry);
        app.uninstall_string = uninstall.map(str::to_owned);
        app
    }

    #[test]
    fn prefers_display_icon() {
        let mut app = registry_app(Some(r"C:\App\unins.exe"));
        app.display_icon = Some(r#""C:\App\app.exe",0"#.into());
        assert_eq!(
            icon_spec_for(&app).as_deref(),
            Some(r#""C:\App\app.exe",0"#)
        );
    }

    #[test]
    fn falls_back_to_quoted_uninstaller() {
        let app = registry_app(Some(r#""C:\Program Files\App\unins.exe" /S"#));
        assert_eq!(
            icon_spec_for(&app).as_deref(),
            Some(r"C:\Program Files\App\unins.exe")
        );
    }

    #[test]
    fn excludes_generic_launchers() {
        let app = registry_app(Some(r"C:\Windows\System32\msiexec.exe /x {X}"));
        assert_eq!(icon_spec_for(&app), None);
    }

    #[test]
    fn handles_unquoted_exe_with_arguments() {
        let app = registry_app(Some(r"C:\App\unins.exe /S"));
        assert_eq!(icon_spec_for(&app).as_deref(), Some(r"C:\App\unins.exe"));
    }
}
