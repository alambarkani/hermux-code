pub mod action;
mod background;
mod buffer_store;
mod closed_file_tokens;
pub mod command;
mod code_assist;
mod command_handler;
mod editor_groups;
mod encoding_handler;
mod extension_handler;
mod file_handler;
mod folder_trust;
mod formatting;
mod action_handler;
mod activity;
pub mod keymap;
mod language_reports;
mod language_sync;
mod layout;
mod navigation;
mod open_files_snapshot;
mod open_folder;
mod open_requests;
mod problems;
mod recovery;
pub mod shortcut;
mod shortcut_handler;
pub mod shortcut_recording;
mod symbol_rename;
mod update_handler;
#[cfg(test)]
mod tests;
mod workspace_edit;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui::{ColorImage, Context, IconData, TextureHandle, TextureOptions, Ui, ViewportCommand};

use action::{Action, AfterQuitting};
use buffer_store::BufferStore;
use code_assist::{CodeAssist, ShownEditor};
use editor_groups::EditorGroups;
use formatting::FormattingSession;
use keymap::Keymap;
use language_reports::LanguageReports;
use language_sync::DocumentSync;
use navigation::NavigationHistory;
use open_folder::OpenFolder;
use problems::ProblemList;
use shortcut::KeyPress;
use shortcut_recording::ShortcutRecording;
use symbol_rename::SymbolRename;

use crate::docking::PanelPlacement;
use crate::extensions::LoadedExtensions;
use crate::extensions::background_program::BackgroundPrograms;
use crate::extensions::marketplace::Marketplace;
use crate::extensions::settings::ExtensionSettings;
use crate::language::LanguageServers;
use crate::recovery::UnsavedWork;
use crate::running_windows::{OpenRequest, WindowInbox};
use crate::settings::{ConfigStore, Session, Settings};
use crate::theme::ColorTheme;
use crate::ui::activity_bar::SideView;
use crate::ui::dialog::Dialog;
use crate::ui::notifications::Notifications;
use crate::ui::panels::explorer::ExplorerPanel;
use crate::ui::panels::extensions::ExtensionsPanel;
use crate::ui::panels::references::ReferencesPanel;
use crate::ui::panels::search::SearchPanel;
use crate::ui::panels::source_control::SourceControlPanel;
use crate::ui::panels::terminal::TerminalPanel;
use crate::ui::quick_input::QuickInput;
use crate::ui::{fonts, style};
use crate::updater::Updater;
use crate::workspace::trust::FolderTrust;

/// The whole application. Panels only record [`Action`]s, which are carried out here
/// once a frame has been drawn.
pub struct HermuxApp {
    context: Context,
    config: ConfigStore,
    settings: Settings,
    settings_modified: Option<std::time::SystemTime>,
    keymap: Keymap,
    shortcuts_modified: Option<std::time::SystemTime>,
    session: Session,
    /// What the session file has, to only write it after changes.
    saved_session: Session,
    theme: ColorTheme,
    logo: TextureHandle,

    inbox: Option<WindowInbox>,
    folder: Option<OpenFolder>,
    folder_trust: FolderTrust,
    buffers: BufferStore,
    extensions: LoadedExtensions,
    extension_settings: ExtensionSettings,
    marketplace: Marketplace,
    language_servers: LanguageServers,
    background_programs: BackgroundPrograms,
    document_sync: DocumentSync,
    language_reports: Option<LanguageReports>,
    /// What busy language servers do, by their position.
    server_activities: BTreeMap<usize, String>,
    problems: ProblemList,
    groups: EditorGroups,
    history: NavigationHistory,
    closed_files: Vec<PathBuf>,
    unsaved_work: UnsavedWork,

    side_view: SideView,
    is_sidebar_visible: bool,
    is_panel_visible: bool,
    panel_placement: PanelPlacement,
    explorer: ExplorerPanel,
    search: SearchPanel,
    references: ReferencesPanel,
    source_control: SourceControlPanel,
    extensions_panel: ExtensionsPanel,
    terminals: TerminalPanel,

    quick_input: Option<QuickInput>,
    symbol_rename: Option<SymbolRename>,
    code_assist: CodeAssist,
    formatting: Vec<FormattingSession>,
    shown_editor: Option<ShownEditor>,
    dialog: Option<Dialog>,
    notifications: Notifications,
    pending_key: Option<KeyPress>,
    shortcut_recording: Option<ShortcutRecording>,
    actions: Vec<Action>,
    session_saved_at: Instant,
    may_close: bool,
    after_quitting: AfterQuitting,
    updater: Updater,
}

impl HermuxApp {
    /// Starts with what the command line asks for, or with the last session without anything.
    pub fn new(context: &Context, config: ConfigStore, icon: &IconData, request: OpenRequest) -> Self {
        fonts::install(context);
        context.options_mut(|options| options.zoom_with_keyboard = false);
        let (settings, settings_error) = config.load_settings();
        let theme = ColorTheme::load(settings.theme);
        style::apply(context, &theme);
        let session = config.load_session();
        let (config_trust, trust_error) = config.load_folder_trust();
        let mut app = Self {
            context: context.clone(),
            settings_modified: crate::editor::text_file::modified_time(&config.settings_path()),
            marketplace: Marketplace::official(config.extensions_folder(), {
                let context = context.clone();
                move || context.request_repaint()
            }),
            unsaved_work: UnsavedWork::new(config.backups_folder()),
            config,
            settings,
            keymap: Keymap::default(),
            shortcuts_modified: None,
            theme,
            logo: load_logo(context, icon),
            inbox: None,
            folder: None,
            folder_trust: config_trust,
            buffers: BufferStore::default(),
            extensions: LoadedExtensions::default(),
            extension_settings: ExtensionSettings::default(),
            language_servers: LanguageServers::default(),
            background_programs: BackgroundPrograms::default(),
            document_sync: DocumentSync::default(),
            language_reports: None,
            server_activities: BTreeMap::new(),
            problems: ProblemList::default(),
            groups: EditorGroups::default(),
            history: NavigationHistory::default(),
            closed_files: Vec::new(),
            side_view: SideView::Explorer,
            is_sidebar_visible: true,
            is_panel_visible: false,
            panel_placement: session.panel_placement,
            explorer: ExplorerPanel::default(),
            search: SearchPanel::default(),
            references: ReferencesPanel::default(),
            source_control: SourceControlPanel::default(),
            extensions_panel: ExtensionsPanel::default(),
            terminals: TerminalPanel::default(),
            quick_input: None,
            symbol_rename: None,
            code_assist: CodeAssist::default(),
            formatting: Vec::new(),
            shown_editor: None,
            dialog: None,
            notifications: Notifications::default(),
            pending_key: None,
            shortcut_recording: None,
            actions: Vec::new(),
            session_saved_at: Instant::now(),
            may_close: false,
            after_quitting: AfterQuitting::StayClosed,
            updater: Updater::for_this_copy({
                let context = context.clone();
                move || context.request_repaint()
            }),
            saved_session: session.clone(),
            session,
        };
        for error in [settings_error, trust_error].into_iter().flatten() {
            app.notifications.error(error);
        }
        app.reload_shortcuts();
        app.load_extensions();
        app.open_inbox();
        if request.is_empty() {
            if app.settings.restore_session {
                app.restore_session();
            }
        } else {
            app.open_requested(request);
        }
        app.restore_unsaved_work();
        app
    }

    fn open_paths(&mut self, paths: Vec<PathBuf>) {
        let mut request = OpenRequest::default();
        paths.into_iter().for_each(|path| request.add(path));
        self.open_requested(request);
    }

    fn restore_session(&mut self) {
        let session = self.session.clone();
        if let Some(folder) = session.folder.filter(|folder| folder.is_dir()) {
            self.open_folder(&folder);
        }
        self.is_sidebar_visible = !session.is_sidebar_hidden;
        for file in session.open_files.iter().filter(|file| file.path.is_file()) {
            let location = action::Location { line: file.line, columns: 0..0 };
            if file.encoding.is_some() {
                // If this fails, opening it below says why.
                let _ = self.buffers.open(&file.path, file.encoding, &self.theme.code, &self.settings);
            }
            self.open_file(&file.path, Some(&location), false);
        }
        if let Some(active) = session.active_file.filter(|path| self.buffers.find(path).is_some()) {
            self.open_file(&active, None, false);
        }
        if session.is_panel_visible {
            self.show_terminal();
        }
        self.groups.focus_editor();
    }

    fn root(&self) -> Option<&Path> {
        self.folder.as_ref().map(|folder| folder.root.as_path())
    }

    fn active_buffer_id(&self) -> Option<crate::editor::buffer::BufferId> {
        self.groups.active_tab()?.buffer_id()
    }

    /// The last part of the window title and the text in the command centre.
    fn workspace_name(&self) -> String {
        self.root()
            .and_then(|root| root.file_name())
            .map_or_else(|| "HermuxCode".to_owned(), |name| name.to_string_lossy().into_owned())
    }

    fn update_window_title(&self) {
        let workspace = self.workspace_name();
        let title = self
            .active_buffer_id()
            .and_then(|id| self.buffers.get(id))
            .map(|buffer| {
                let marker = if buffer.document.is_dirty() { "● " } else { "" };
                format!("{marker}{} - {workspace}", buffer.document.title())
            })
            .unwrap_or(workspace);
        let title = if title.ends_with("HermuxCode") { title } else { format!("{title} - HermuxCode") };
        let is_shown = self.context.input(|input| input.viewport().title.as_deref() == Some(title.as_str()));
        if !is_shown {
            self.context.send_viewport_cmd(ViewportCommand::Title(title));
        }
    }
}

impl eframe::App for HermuxApp {
    fn logic(&mut self, _context: &Context, _frame: &mut eframe::Frame) {
        self.come_forward_for_requests();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.update(ui);
    }

    fn clear_color(&self, _visuals: &eframe::egui::Visuals) -> [f32; 4] {
        self.theme.color("titleBar.activeBackground").to_normalized_gamma_f32()
    }

    /// Window layout is remembered in the session file instead.
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_session();
        self.finish_backups();
        if self.after_quitting == AfterQuitting::Restart {
            self.start_again();
        }
    }
}

impl HermuxApp {
    /// Runs one frame.
    pub fn update(&mut self, ui: &mut Ui) {
        self.poll_background_work();
        self.handle_close_request();
        self.handle_dropped_files();
        self.record_shortcut();
        self.handle_assist_keys();
        self.handle_shortcuts();
        self.show_window(ui);
        self.show_overlays();
        for action in std::mem::take(&mut self.actions) {
            self.perform(action);
        }
        self.record_place();
        self.update_window_title();
    }
}

fn load_logo(context: &Context, icon: &IconData) -> TextureHandle {
    let size = [icon.width as usize, icon.height as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    // The logo is shown much smaller than it is, which looks rough without mipmaps.
    let options = TextureOptions {
        mipmap_mode: Some(eframe::egui::TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    context.load_texture("logo", image, options)
}
