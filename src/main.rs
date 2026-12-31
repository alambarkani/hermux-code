#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod docking;
mod editor;
mod extensions;
mod fuzzy;
mod git;
mod http;
mod language;
mod process;
mod settings;
mod terminal;
mod theme;
mod ui;
mod updater;
mod workspace;

use std::path::PathBuf;

use app::HermuxApp;
use eframe::egui::ViewportBuilder;
use settings::ConfigStore;

const ICON: &[u8] = include_bytes!("../assets/branding/HermuxCode_AppIcon.png");

fn main() -> eframe::Result {
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let icon = eframe::icon_data::from_png_bytes(ICON).expect("the bundled icon is a valid PNG");
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("HermuxCode")
            .with_app_id("HermuxCode-egui")
            .with_icon(icon.clone())
            .with_decorations(false)
            .with_resizable(true)
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([640.0, 400.0]),
        persist_window: true,
        ..Default::default()
    };
    eframe::run_native(
        "HermuxCode-egui",
        options,
        Box::new(move |creation| {
            Ok(Box::new(HermuxApp::new(
                &creation.egui_ctx,
                ConfigStore::for_user(),
                &icon,
                paths,
            )))
        }),
    )
}
