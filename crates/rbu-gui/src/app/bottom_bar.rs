//! Status bar: the tab-aware summary and the transient message.

use super::*;

impl RbuApp {
    pub(super) fn bottom_bar(&mut self, root: &mut egui::Ui) {
        let tokens = *theme::tokens(root);
        let frame = egui::Frame::new()
            .fill(tokens.sunken)
            .inner_margin(egui::Margin {
                left: 12,
                right: 12,
                top: 0,
                bottom: 4,
            });
        egui::Panel::bottom("status-bar")
            .frame(frame)
            .show_separator_line(false)
            .show(root, |ui| {
                let rect = ui.max_rect();
                // The top edge carries the hairline; the 4px inset moves inside.
                ui.painter().hline(
                    rect.x_range(),
                    rect.top() + 0.5,
                    egui::Stroke::new(1.0, tokens.border),
                );
                ui.add_space(4.0);
                ui.set_min_height(18.0);
                ui.horizontal(|ui| {
                    let summary = match self.tab {
                        Tab::Applications => format!(
                            "{} shown / {} total",
                            self.model.visible_count(),
                            self.model.apps.len()
                        ),
                        Tab::Startup => match self.startup.listing.as_ref() {
                            None => "Loading startup entries…".to_owned(),
                            Some(listing) => {
                                let enabled =
                                    listing.entries.iter().filter(|entry| entry.enabled).count();
                                let total = listing.entries.len();
                                let filtered = !self.startup.query.is_empty()
                                    || self.startup.filters.active_count() > 0;
                                let shown = self.startup.row_count();
                                startup_summary(shown, total, enabled, filtered)
                            }
                        },
                        Tab::Hidden => format!(
                            "{} hidden · {} shown",
                            self.model.hidden_count(),
                            self.model.visible_count()
                        ),
                    };
                    ui.label(
                        egui::RichText::new(summary)
                            .size(11.0)
                            .color(tokens.text_muted),
                    );
                    let (selected, selected_bytes) = match self.tab {
                        Tab::Applications | Tab::Hidden => (
                            self.model.selected_count(),
                            Some(self.model.selected_size_bytes()),
                        ),
                        Tab::Startup => (self.startup.selection.count(), None),
                    };
                    if selected > 0 {
                        ui.label(egui::RichText::new("·").size(11.0).color(tokens.text_faint));
                        ui.label(
                            egui::RichText::new(selection_summary(selected, selected_bytes))
                                .size(11.0)
                                .color(tokens.text_muted),
                        );
                    }
                    if self.scanning {
                        ui.add(egui::Spinner::new().size(12.0));
                        ui.label(
                            egui::RichText::new("Scanning installed apps…")
                                .size(11.0)
                                .color(tokens.accent_text),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new("F5 rescan  ·  Ctrl+F search")
                                .size(11.0)
                                .color(tokens.text_faint),
                        );
                        if let Some(status) = &self.status {
                            if status.at.elapsed() < Duration::from_secs(10) {
                                let color = if status.error {
                                    tokens.danger
                                } else {
                                    tokens.success
                                };
                                ui.label(egui::RichText::new("●").size(8.0).color(color));
                                let label = egui::Label::new(
                                    egui::RichText::new(&status.text).size(11.0).color(color),
                                )
                                .truncate();
                                ui.add(label).on_hover_text(&status.text);
                            }
                        }
                    });
                });
            });
    }
}

pub(super) fn startup_summary(
    shown: usize,
    total: usize,
    enabled: usize,
    filtered: bool,
) -> String {
    if filtered {
        format!("{shown} shown / {total} startup items · {enabled} enabled")
    } else {
        format!("{enabled} enabled · {total} startup items")
    }
}

/// Applications and Hidden include the selected byte total; Startup entries
/// have no size, so their summary stays count-only.
fn selection_summary(count: usize, bytes: Option<u64>) -> String {
    match bytes {
        Some(bytes) => format!("{count} selected · {}", format_size(Some(bytes))),
        None => format!("{count} selected"),
    }
}

#[cfg(test)]
mod tests {
    use super::selection_summary;

    #[test]
    fn selection_summary_omits_size_only_for_startup() {
        assert_eq!(selection_summary(3, Some(2_048)), "3 selected · 2.0 KB");
        assert_eq!(selection_summary(3, None), "3 selected");
    }
}
