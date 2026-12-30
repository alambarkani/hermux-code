use std::time::{Duration, Instant};

use eframe::egui::{Align2, Area, Context, Id, Layout, Margin, Order, RichText, Stroke, Vec2};

use super::widgets::icon_button;
use super::{fonts, icons, style};
use crate::theme::ColorTheme;

const MAX_VISIBLE: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Info,
    Error,
}

struct Notification {
    severity: Severity,
    text: String,
    expires: Instant,
}

/// Messages in the bottom right corner that disappear on their own.
#[derive(Default)]
pub struct Notifications {
    visible: Vec<Notification>,
}

impl Notifications {
    pub fn info(&mut self, text: impl Into<String>) {
        self.push(Severity::Info, text.into(), Duration::from_secs(6));
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.push(Severity::Error, text.into(), Duration::from_secs(15));
    }

    fn push(&mut self, severity: Severity, text: String, lifetime: Duration) {
        self.visible.retain(|notification| notification.text != text);
        self.visible.push(Notification {
            severity,
            text,
            expires: Instant::now() + lifetime,
        });
        if self.visible.len() > MAX_VISIBLE {
            self.visible.remove(0);
        }
    }

    #[cfg(test)]
    pub fn texts(&self) -> Vec<&str> {
        self.visible.iter().map(|notification| notification.text.as_str()).collect()
    }

    pub fn show(&mut self, context: &Context, theme: &ColorTheme) {
        let now = Instant::now();
        self.visible.retain(|notification| notification.expires > now);
        let Some(next) = self.visible.iter().map(|notification| notification.expires).min() else {
            return;
        };
        context.request_repaint_after(next - now);
        let mut dismissed = None;
        Area::new(Id::unique("notifications"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-12.0, -style::STATUS_BAR_HEIGHT - 12.0))
            .show(context, |ui| {
                for (index, notification) in self.visible.iter().enumerate() {
                    style::card(theme, theme.color("notifications.background"))
                        .stroke(Stroke::new(1.0, theme.color("notifications.border")))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(380.0);
                            ui.horizontal_top(|ui| {
                                let (icon, color) = match notification.severity {
                                    Severity::Info => (icons::CHECK, theme.color("notificationsInfoIcon.foreground")),
                                    Severity::Error => (icons::ERROR, theme.color("notificationsErrorIcon.foreground")),
                                };
                                ui.label(RichText::new(icon).font(fonts::icon(16.0)).color(color));
                                ui.allocate_ui_with_layout(
                                    Vec2::new(320.0, 0.0),
                                    Layout::top_down(eframe::egui::Align::Min),
                                    |ui| {
                                        ui.set_width(320.0);
                                        ui.label(RichText::new(&notification.text).color(theme.color("notifications.foreground")));
                                    },
                                );
                                if icon_button(ui, theme, icons::CLOSE, "Dismiss").clicked() {
                                    dismissed = Some(index);
                                }
                            });
                        });
                }
            });
        if let Some(index) = dismissed {
            self.visible.remove(index);
        }
    }
}
