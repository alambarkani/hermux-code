use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::time::{Duration, Instant};

use eframe::egui::{Event, Key, Modifiers, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use tempfile::TempDir;

use crate::app::HermuxApp;
use crate::app::command::Command;
use crate::extensions::marketplace::tests::{marketplace_for, published};
use crate::recovery::UnsavedWork;
use crate::running_windows::{OpenRequest, hand_over};
use crate::settings::ConfigStore;
use crate::workspace::trust::FolderTrust;

const TIMEOUT: Duration = Duration::from_secs(60);

/// Runs the real application without a window, on a folder of its own.
pub struct Driver {
    pub harness: Harness<'static, HermuxApp>,
    pub workspace: TempDir,
    config: TempDir,
}

impl Driver {
    /// Opens a folder with these files, which the user has trusted before.
    pub fn new(files: &[(&str, &str)]) -> Self {
        Self::with_trust(files, |trust, workspace| trust.decide(workspace, true))
    }

    pub fn with_unknown_folder(files: &[(&str, &str)]) -> Self {
        Self::with_trust(files, |_, _| {})
    }

    fn with_trust(files: &[(&str, &str)], decide: impl Fn(&mut FolderTrust, &Path)) -> Self {
        let workspace = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = workspace.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let config = tempfile::tempdir().unwrap();
        let mut trust = FolderTrust::default();
        decide(&mut trust, workspace.path());
        ConfigStore::in_folder(config.path().to_path_buf()).save_folder_trust(&trust).unwrap();
        let paths = vec![workspace.path().to_path_buf()];
        let mut driver = Self {
            harness: start(config.path(), paths),
            workspace,
            config,
        };
        driver.step();
        driver
    }

    /// Closes the application and starts it again with the same configuration.
    pub fn restart(&mut self) {
        self.harness.state_mut().save_session();
        self.harness = start(self.config.path(), Vec::new());
        self.step();
    }

    /// Starts the application again without closing it first.
    pub fn crash(&mut self) {
        let app = self.harness.state_mut();
        app.save_session();
        // Dropping it releases its lock like the end of the process would.
        app.unsaved_work = UnsavedWork::new(self.config.path().join("elsewhere"));
        self.harness = start(self.config.path(), Vec::new());
        self.step();
    }

    /// Adds an extension with this manifest to the configuration.
    pub fn install_extension(&mut self, name: &str, manifest: &str) {
        self.write_extension(name, manifest);
        self.run(Command::ReloadExtensions);
    }

    /// Like somebody else would, so the application does not know yet.
    pub fn write_extension(&self, name: &str, manifest: &str) {
        let folder = self.config.path().join("extensions").join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("extension.ron"), manifest).unwrap();
    }

    /// Replaces the marketplace with one that only has this extension.
    pub fn offer_extension(&mut self, id: &str, version: &str, manifest: &str) {
        self.offer_extension_files(id, version, &[("extension.ron", manifest)]);
    }

    pub fn offer_extension_files(&mut self, id: &str, version: &str, files: &[(&str, &str)]) {
        let files = published(id, version, files);
        let folder = self.config.path().join("extensions");
        self.app().marketplace = marketplace_for(&folder, files, || {});
    }

    /// Like a program that is started while this one is running.
    pub fn hand_over(&self, request: &OpenRequest) -> bool {
        hand_over(&ConfigStore::in_folder(self.config.path().to_path_buf()).windows_folder(), request)
    }

    pub fn app(&mut self) -> &mut HermuxApp {
        self.harness.state_mut()
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.workspace.path().join(name)
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    /// Draws a few frames, enough for actions to show their effect.
    pub fn step(&mut self) {
        self.harness.run_steps(4);
    }

    pub fn wait_until(&mut self, what: &str, done: impl Fn(&HermuxApp) -> bool) {
        let started = Instant::now();
        let mut messages: Vec<String> = Vec::new();
        while !done(self.harness.state()) {
            for message in self.harness.state().notifications.texts() {
                if messages.iter().all(|seen| seen != message) {
                    messages.push(message.to_owned());
                }
            }
            assert!(started.elapsed() < TIMEOUT, "timed out waiting until {what}, messages: {messages:?}");
            std::thread::sleep(Duration::from_millis(10));
            self.harness.step();
        }
        self.step();
    }

    pub fn wait_for_label(&mut self, label: &str) {
        let started = Instant::now();
        while !self.has_label(label) {
            assert!(started.elapsed() < TIMEOUT, "timed out waiting for {label}");
            std::thread::sleep(Duration::from_millis(10));
            self.step();
        }
    }

    pub fn run(&mut self, command: Command) {
        self.app().run(command);
        self.step();
    }

    pub fn open(&mut self, name: &str) {
        let path = self.path(name);
        self.app().open_file(&path, None, false);
        self.step();
    }

    pub fn press(&mut self, modifiers: Modifiers, key: Key) {
        self.harness.key_press_modifiers(modifiers, key);
        self.step();
    }

    pub fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            self.harness.event(Event::Text(character.to_string()));
        }
        self.step();
    }

    pub fn click(&mut self, label: &str) {
        self.harness.get_by_label(label).click();
        self.step();
    }

    /// For labels that also exist further up in the window.
    pub fn click_last(&mut self, label: &str) {
        self.harness.get_all_by_label(label).last().unwrap().click();
        self.step();
    }

    /// Presses the mouse button at one point and moves to another without releasing it.
    pub fn start_drag(&mut self, from: Pos2, to: Pos2) {
        self.harness.hover_at(from);
        self.harness.step();
        self.harness.drag_at(from);
        self.harness.step();
        for position in [from.lerp(to, 0.5), to] {
            self.harness.hover_at(position);
            self.harness.step();
        }
    }

    pub fn drop_at(&mut self, position: Pos2) {
        self.harness.drop_at(position);
        self.step();
    }

    pub fn drag(&mut self, from: Pos2, to: Pos2) {
        self.start_drag(from, to);
        self.drop_at(to);
    }

    pub fn has_label(&self, label: &str) -> bool {
        self.harness.query_all_by_label(label).next().is_some()
    }

    /// Text of the active editor.
    pub fn text(&mut self) -> String {
        let app = self.app();
        let id = app.active_buffer_id().expect("an editor is active");
        app.buffers.get(id).unwrap().document.text()
    }

    pub fn tab_titles(&mut self) -> Vec<String> {
        let app = self.app();
        app.groups
            .iter()
            .flat_map(|group| &group.tabs)
            .filter_map(|tab| Some(app.buffers.get(tab.buffer_id()?)?.document.title()))
            .collect()
    }

    pub fn git(&self, arguments: &[&str]) {
        let output = Process::new("git")
            .current_dir(self.workspace.path())
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(arguments)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
    }
}

fn start(config: &Path, paths: Vec<PathBuf>) -> Harness<'static, HermuxApp> {
    let config = ConfigStore::in_folder(config.to_path_buf());
    let mut request = OpenRequest::default();
    paths.into_iter().for_each(|path| request.add(path));
    let icon = eframe::icon_data::from_png_bytes(crate::ICON).unwrap_or_default();
    Harness::builder()
        .with_size([1440.0, 900.0])
        .with_step_dt(1.0 / 60.0)
        .build_eframe(move |creation| HermuxApp::new(&creation.egui_ctx, config, &icon, request))
}
