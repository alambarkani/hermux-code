#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod atomic_file;
mod command_line;
mod crash_log;
mod docking;
mod editor;
mod extensions;
mod fuzzy;
mod git;
mod http;
mod language;
mod process;
mod program_folder;
mod recovery;
mod running_windows;
mod settings;
mod terminal;
mod theme;
mod ui;
mod updater;
mod workspace;

use std::time::Duration;

use app::HermuxApp;
use command_line::CommandLine;
use eframe::egui::ViewportBuilder;
use process::launcher::TIME_TO_EXIT;
use process::running_programs;
use settings::ConfigStore;

/// The window is already gone by then, so nobody has to watch this.
const PATIENCE_WITH_PROGRAMS: Duration = TIME_TO_EXIT.saturating_add(Duration::from_secs(1));
const ICON: &[u8] = include_bytes!("../assets/branding/HermuxCode_AppIcon.png");

fn main() -> eframe::Result {
    let config = ConfigStore::for_user();
    let crash_log = config.crash_log_path();
    crash_log::record_panics(crash_log.clone());
    let CommandLine { request, reuses_window } = CommandLine::parse(std::env::args_os().skip(1));
    if reuses_window && running_windows::hand_over(&config.windows_folder(), &request) {
        return Ok(());
    }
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
    let result = eframe::run_native(
        "HermuxCode-egui",
        options,
        Box::new(move |creation| {
            Ok(Box::new(HermuxApp::new(
                &creation.egui_ctx,
                config,
                &icon,
                request,
            )))
        }),
    );
    running_programs::wait_until_all_ended(PATIENCE_WITH_PROGRAMS);
    if let Err(error) = &result {
        let _ = crash_log::record(&crash_log, &format!("The window could not be opened: {error}"));
    }
    result
}
