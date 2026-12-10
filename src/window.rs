use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use adw::prelude::*;
use gtk::gio;
use gtk::glib;
use gtk::glib::variant::ToVariant;

use crate::cli::{Cli, Command, RunOptions};
use crate::events::{AppEvent, CaptureInfo};
use crate::i18n::{I18n, Lang, ensure_user_locales};
use crate::indicator::Indicator;
use crate::logging;
use crate::paths;
use crate::placement;
use crate::portal::AsyncService;
use crate::recorder::{Recorder, RecorderConfig};
use crate::region;
use crate::settings::{Appearance, AudioSource, CaptureMode, Language, Settings, VideoQuality};
use crate::tray::{self, TrayLabels};
use crate::utils::{Crop, Rect, crop_for_selection, format_elapsed};

pub const APP_ID: &str = "io.github.recordscreen.RecordScreen";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UiState {
    Idle,
    WaitingPortal,
    SelectingArea,
    Starting,
    Recording,
    Stopping,
}

pub struct MainWindow {
    app: adw::Application,
    window: adw::ApplicationWindow,
    toast_overlay: adw::ToastOverlay,
    menu_button: gtk::MenuButton,
    capture_row: adw::ComboRow,
    audio_row: adw::ComboRow,
    quality_row: adw::ComboRow,
    format_row: adw::ActionRow,

    settings_window: adw::Window,
    settings_toast: adw::ToastOverlay,
    settings_group_files: adw::PreferencesGroup,
    settings_save_row: adw::ActionRow,
    settings_folder_button: gtk::Button,
    settings_group_interface: adw::PreferencesGroup,
    settings_appearance_row: adw::ComboRow,
    settings_language_row: adw::ComboRow,

    record_button: gtk::Button,
    record_action: gio::SimpleAction,
    record_label: gtk::Label,
    hint_label: gtk::Label,

    settings: RefCell<Settings>,
    run: RefCell<RunOptions>,
    i18n: RefCell<I18n>,
    state: Cell<UiState>,
    updating: Cell<bool>,
    deps_ok: Cell<bool>,

    event_tx: Sender<AppEvent>,
    service: AsyncService,
    tray_handle: Option<std::sync::Arc<ksni::Handle<tray::Tray>>>,

    capture: RefCell<Option<CaptureInfo>>,
    recorder: RefCell<Option<Recorder>>,
    indicator: RefCell<Option<Indicator>>,
    recording_monitor: RefCell<Option<gtk::gdk::Monitor>>,
    recording_path: RefCell<Option<std::path::PathBuf>>,
    stop_timeout: RefCell<Option<glib::SourceId>>,
    last_tick: Cell<u64>,
    pending_quit: Cell<bool>,
    portal_closed: Cell<bool>,
    centered: Cell<bool>,
    self_weak: RefCell<Weak<MainWindow>>,
}

/// The folder recordings are written to: the custom one from settings when set,
/// otherwise the default folder for the current interface language.
fn recordings_dir_for(settings: &Settings, lang: Lang) -> std::path::PathBuf {
    settings
        .save_folder
        .as_deref()
        .map(paths::expand_path)
        .unwrap_or_else(|| paths::recordings_dir(lang))
}

impl MainWindow {
    pub fn new(app: &adw::Application, options: RunOptions) -> Rc<Self> {
        let settings = Settings::load();
        let language = options.language.unwrap_or(settings.language);
        let i18n = I18n::load(language);
        let initial_dir = options
            .output
            .clone()
            .unwrap_or_else(|| recordings_dir_for(&settings, i18n.lang()));
        let (event_tx, event_rx) = mpsc::channel();

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(i18n.t("window_title"))
            .default_width(520)
            .default_height(560)
            .icon_name(APP_ID)
            .build();

        let header = adw::HeaderBar::new();
        let menu_button = gtk::MenuButton::new();
        menu_button.set_icon_name("open-menu-symbolic");
        menu_button.set_tooltip_text(Some(&i18n.t("menu")));
        header.pack_end(&menu_button);

        // AdwToolbarView is only available in libadwaita 1.4+. Debian 12
        // ships 1.2, so a plain vertical box provides the same layout here.
        let toolbar_view = gtk::Box::new(gtk::Orientation::Vertical, 0);
        toolbar_view.append(&header);

        let toast_overlay = adw::ToastOverlay::new();
        let page = adw::PreferencesPage::new();

        let group_recording = adw::PreferencesGroup::new();
        let capture_row = adw::ComboRow::new();
        capture_row.add_prefix(&gtk::Image::from_icon_name("video-display-symbolic"));

        let audio_row = adw::ComboRow::new();
        audio_row.add_prefix(&gtk::Image::from_icon_name(
            "audio-input-microphone-symbolic",
        ));

        let quality_row = adw::ComboRow::new();
        quality_row.add_prefix(&gtk::Image::from_icon_name("video-x-generic-symbolic"));

        let format_row = adw::ActionRow::new();
        format_row.set_activatable(false);

        group_recording.add(&capture_row);
        group_recording.add(&audio_row);
        group_recording.add(&quality_row);
        group_recording.add(&format_row);
        page.add(&group_recording);

        let record_group = adw::PreferencesGroup::new();
        let record_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        record_box.set_halign(gtk::Align::Center);
        record_box.set_valign(gtk::Align::Center);
        record_box.set_margin_top(14);
        record_box.set_margin_bottom(18);

        let record_button = gtk::Button::new();
        record_button.add_css_class("record-button");
        record_button.set_halign(gtk::Align::Center);
        record_button.set_tooltip_text(Some(&i18n.t("record")));
        record_button.set_child(Some(&gtk::Image::from_resource(
            "/io/github/recordscreen/RecordScreen/icons/scalable/apps/io.github.recordscreen.RecordScreen.svg",
        )));

        let record_label = gtk::Label::new(Some(&i18n.t("record")));
        record_label.add_css_class("record-title");
        record_label.set_halign(gtk::Align::Center);

        let hint_label = gtk::Label::new(Some(&i18n.t("record_hint")));
        hint_label.add_css_class("record-hint");
        hint_label.set_halign(gtk::Align::Center);
        hint_label.set_wrap(true);
        hint_label.set_justify(gtk::Justification::Center);
        hint_label.set_max_width_chars(44);

        record_box.append(&record_button);
        record_box.append(&record_label);
        record_box.append(&hint_label);
        record_group.add(&record_box);
        page.add(&record_group);

        toast_overlay.set_child(Some(&page));
        toast_overlay.set_vexpand(true);
        toolbar_view.append(&toast_overlay);
        window.set_content(Some(&toolbar_view));

        // Secondary window for the less frequently used options. Keeping it
        // separate lets the main window stay compact.
        let settings_window = adw::Window::builder()
            .application(app)
            .title(i18n.t("settings"))
            .default_width(480)
            .default_height(400)
            .transient_for(&window)
            .build();
        let settings_header = adw::HeaderBar::new();
        let settings_toolbar = gtk::Box::new(gtk::Orientation::Vertical, 0);
        settings_toolbar.append(&settings_header);
        let settings_toast = adw::ToastOverlay::new();
        let settings_page = adw::PreferencesPage::new();

        let settings_group_files = adw::PreferencesGroup::new();
        let settings_save_row = adw::ActionRow::new();
        settings_save_row.set_subtitle(&paths::display_path(&initial_dir));
        let settings_folder_button = gtk::Button::new();
        settings_folder_button.set_icon_name("folder-open-symbolic");
        settings_folder_button.add_css_class("flat");
        settings_folder_button.add_css_class("folder-button");
        settings_folder_button.set_valign(gtk::Align::Center);
        settings_save_row.add_suffix(&settings_folder_button);
        settings_group_files.add(&settings_save_row);
        settings_page.add(&settings_group_files);

        let settings_group_interface = adw::PreferencesGroup::new();
        let settings_appearance_row = adw::ComboRow::new();
        settings_appearance_row.add_prefix(&gtk::Image::from_icon_name(
            "applications-graphics-symbolic",
        ));
        let settings_language_row = adw::ComboRow::new();
        settings_language_row.add_prefix(&gtk::Image::from_icon_name(
            "preferences-desktop-locale-symbolic",
        ));
        settings_group_interface.add(&settings_appearance_row);
        settings_group_interface.add(&settings_language_row);
        settings_page.add(&settings_group_interface);

        settings_toast.set_child(Some(&settings_page));
        settings_toast.set_vexpand(true);
        settings_toolbar.append(&settings_toast);
        settings_window.set_content(Some(&settings_toolbar));

        let record_action = gio::SimpleAction::new("record", None);
        window.add_action(&record_action);
        app.set_accels_for_action("win.record", &["<Control>r"]);

        let audio_enabled = options.audio.unwrap_or(settings.audio_source) != AudioSource::None;
        let deps_ok = gstreamer_ready(audio_enabled);
        let service = AsyncService::new(event_tx.clone())
            .unwrap_or_else(|error| panic!("record-screen: {error}"));
        let tray_handle = tray::spawn(
            service.runtime(),
            event_tx.clone(),
            TrayLabels::from_i18n(&i18n),
        );

        let this = Rc::new(Self {
            app: app.clone(),
            window: window.clone(),
            toast_overlay,
            menu_button: menu_button.clone(),
            capture_row,
            audio_row,
            quality_row,
            format_row,
            settings_window,
            settings_toast,
            settings_group_files,
            settings_save_row,
            settings_folder_button,
            settings_group_interface,
            settings_appearance_row,
            settings_language_row,
            record_button: record_button.clone(),
            record_action,
            record_label,
            hint_label,
            settings: RefCell::new(settings),
            run: RefCell::new(options),
            i18n: RefCell::new(i18n),
            state: Cell::new(UiState::Idle),
            updating: Cell::new(false),
            deps_ok: Cell::new(deps_ok),
            event_tx,
            service,
            tray_handle,
            capture: RefCell::new(None),
            recorder: RefCell::new(None),
            indicator: RefCell::new(None),
            recording_monitor: RefCell::new(None),
            recording_path: RefCell::new(None),
            stop_timeout: RefCell::new(None),
            last_tick: Cell::new(0),
            pending_quit: Cell::new(false),
            portal_closed: Cell::new(false),
            centered: Cell::new(false),
            self_weak: RefCell::new(Weak::new()),
        });
        *this.self_weak.borrow_mut() = Rc::downgrade(&this);

        this.wire_actions();
        this.wire_rows();
        this.wire_window();
        this.apply_appearance();
        this.retranslate();
        this.start_event_loop(event_rx);
        this
    }

    pub fn present(&self) {
        // An explicit presentation (tray menu, desktop launch, `record-screen`)
        // ends the hidden mode, so later GUI recordings behave normally.
        self.run.borrow_mut().hidden = false;

        // The first presentation is the only one that needs the compositor to
        // choose a position for the window. Later presentations keep the
        // position the window already has.
        let center = if self.centered.replace(true) {
            None
        } else {
            placement::CenterNewWindows::enable()
        };

        self.window.present();
        if let Some(center) = center {
            center.restore_after_delay();
        }
    }

    /// Reveal the window after a recording unless it was started with
    /// `--hidden`; in that case the app stays in the tray.
    fn reveal(&self) {
        if !self.run.borrow().hidden {
            self.window.present();
        }
    }

    fn weak(&self) -> Weak<MainWindow> {
        self.self_weak.borrow().clone()
    }

    fn effective_capture_mode(&self) -> CaptureMode {
        self.run
            .borrow()
            .mode
            .unwrap_or(self.settings.borrow().capture_mode)
    }

    fn effective_audio_source(&self) -> AudioSource {
        self.run
            .borrow()
            .audio
            .unwrap_or(self.settings.borrow().audio_source)
    }

    fn effective_quality(&self) -> VideoQuality {
        self.run
            .borrow()
            .quality
            .unwrap_or(self.settings.borrow().quality)
    }

    fn effective_language(&self) -> Language {
        self.run
            .borrow()
            .language
            .unwrap_or(self.settings.borrow().language)
    }

    /// Apply options from a new command-line invocation. The overrides are
    /// kept only for this run and are not written to `settings.toml`.
    pub fn apply_run_options(&self, options: &RunOptions) {
        let previous_language = self.effective_language();
        *self.run.borrow_mut() = options.clone();
        let language = self.effective_language();
        if language != previous_language {
            self.i18n.replace(I18n::load(language));
            self.update_tray();
        }
        self.retranslate();
        self.refresh_deps();
    }

    fn refresh_deps(&self) {
        let audio = self.effective_audio_source() != AudioSource::None;
        self.deps_ok.set(gstreamer_ready(audio));
        self.update_state_ui();
    }

    fn schedule_start(&self) {
        if self.state.get() != UiState::Idle {
            return;
        }
        let weak = self.weak();
        glib::timeout_add_seconds_local(1, move || {
            if let Some(this) = weak.upgrade() {
                this.start_recording();
            }
            glib::ControlFlow::Break
        });
    }

    pub fn toggle_with_options(&self, options: RunOptions) {
        if self.state.get() == UiState::Idle {
            self.apply_run_options(&options);
            self.start_recording();
        } else {
            self.stop_recording();
        }
    }

    fn wire_actions(&self) {
        let weak = self.weak();
        {
            let weak = weak.clone();
            self.settings_folder_button.connect_clicked(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.choose_save_folder();
                }
            });
        }
        {
            // The big round button is a plain GtkButton, so it needs an
            // explicit handler; adding the action alone does not make it
            // activate the action.
            let weak = weak.clone();
            self.record_button.connect_clicked(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.start_recording();
                }
            });
        }
        {
            let weak = weak.clone();
            self.record_action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    this.start_recording();
                }
            });
        }

        {
            // Invoked from the "recording saved" notification. The target is
            // the finished file path.
            let action = gio::SimpleAction::new("open-recording", Some(glib::VariantTy::STRING));
            action.connect_activate(|_, parameter| {
                if let Some(path) = parameter.and_then(|value| value.get::<String>()) {
                    reveal_in_file_manager(std::path::Path::new(&path));
                }
            });
            self.app.add_action(&action);
        }

        for (name, callback) in [
            ("open-folder", MainWindow::open_folder as fn(&Self)),
            ("edit-translations", MainWindow::edit_translations),
            ("reload-translations", MainWindow::reload_translations),
            ("settings", MainWindow::open_settings),
            ("about", MainWindow::show_about),
            ("quit", MainWindow::quit),
        ] {
            let action = gio::SimpleAction::new(name, None);
            let weak = weak.clone();
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    callback(&this);
                }
            });
            self.window.add_action(&action);
        }

        gtk::Window::set_default_icon_name(APP_ID);
    }

    fn wire_rows(&self) {
        let weak = self.weak();

        {
            let weak = weak.clone();
            self.capture_row
                .connect_notify_local(Some("selected"), move |row, _| {
                    if let Some(this) = weak.upgrade() {
                        if this.updating.get() {
                            return;
                        }
                        this.run.borrow_mut().mode = None;
                        this.settings.borrow_mut().capture_mode = match row.selected() {
                            1 => CaptureMode::Area,
                            _ => CaptureMode::Fullscreen,
                        };
                        let _ = this.settings.borrow().save();
                        this.update_state_ui();
                    }
                });
        }

        {
            let weak = weak.clone();
            self.audio_row
                .connect_notify_local(Some("selected"), move |row, _| {
                    if let Some(this) = weak.upgrade() {
                        if this.updating.get() {
                            return;
                        }
                        this.run.borrow_mut().audio = None;
                        this.settings.borrow_mut().audio_source = match row.selected() {
                            1 => AudioSource::System,
                            2 => AudioSource::None,
                            _ => AudioSource::Microphone,
                        };
                        let _ = this.settings.borrow().save();
                        this.refresh_deps();
                        this.update_format_subtitle();
                    }
                });
        }

        {
            let weak = weak.clone();
            self.quality_row
                .connect_notify_local(Some("selected"), move |row, _| {
                    if let Some(this) = weak.upgrade() {
                        if this.updating.get() {
                            return;
                        }
                        this.run.borrow_mut().quality = None;
                        this.settings.borrow_mut().quality = match row.selected() {
                            0 => VideoQuality::High,
                            2 => VideoQuality::Economy,
                            _ => VideoQuality::Standard,
                        };
                        let _ = this.settings.borrow().save();
                        this.update_format_subtitle();
                    }
                });
        }

        {
            let weak = weak.clone();
            self.settings_appearance_row
                .connect_notify_local(Some("selected"), move |row, _| {
                    if let Some(this) = weak.upgrade() {
                        if this.updating.get() {
                            return;
                        }
                        this.settings.borrow_mut().appearance = match row.selected() {
                            1 => Appearance::Light,
                            2 => Appearance::Dark,
                            _ => Appearance::System,
                        };
                        let _ = this.settings.borrow().save();
                        this.apply_appearance();
                    }
                });
        }

        {
            let weak = weak.clone();
            self.settings_language_row
                .connect_notify_local(Some("selected"), move |row, _| {
                    if let Some(this) = weak.upgrade() {
                        if this.updating.get() {
                            return;
                        }
                        let language = I18n::language_from_index(row.selected());
                        // Rebuilding the combo models from inside this signal
                        // re-enters libadwaita's list view and can deadlock.
                        // Let the selection change finish first.
                        let weak = this.weak();
                        glib::idle_add_local_once(move || {
                            if let Some(this) = weak.upgrade() {
                                this.change_language(language);
                            }
                        });
                    }
                });
        }
    }

    fn change_language(&self, language: crate::settings::Language) {
        self.run.borrow_mut().language = None;
        self.settings.borrow_mut().language = language;
        let _ = self.settings.borrow().save();
        self.i18n.replace(I18n::load(language));
        self.retranslate();
        self.update_tray();
    }

    fn wire_window(&self) {
        let weak = self.weak();
        self.window.connect_close_request(move |_| {
            // Closing the window only hides it; the application keeps running
            // in the tray and can be quit from its menu.
            if let Some(this) = weak.upgrade() {
                this.settings_window.set_visible(false);
                this.window.set_visible(false);
            }
            glib::Propagation::Stop
        });

        let weak = self.weak();
        self.settings_window.connect_close_request(move |_| {
            // The settings window is a companion of the main window, so closing
            // it just hides it instead of destroying it.
            if let Some(this) = weak.upgrade() {
                this.settings_window.set_visible(false);
            }
            glib::Propagation::Stop
        });
    }

    fn start_event_loop(self: &Rc<Self>, receiver: Receiver<AppEvent>) {
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(50), move || {
            if let Some(this) = weak.upgrade() {
                while let Ok(event) = receiver.try_recv() {
                    this.handle_event(event);
                }
            }
            glib::ControlFlow::Continue
        });
    }

    fn handle_event(&self, event: AppEvent) {
        match event {
            AppEvent::PortalReady(info) => self.on_portal_ready(info),
            AppEvent::PortalFailed { message, cancelled } => {
                self.on_portal_failed(message, cancelled)
            }
            AppEvent::PortalClosed => self.on_portal_closed(),
            AppEvent::PipelinePlaying => self.on_pipeline_playing(),
            AppEvent::PipelineEos => self.on_pipeline_eos(),
            AppEvent::PipelineError(error) => self.on_pipeline_error(error),
            AppEvent::Stop => self.stop_recording(),
            AppEvent::ShowWindow => self.present(),
            AppEvent::OpenFolder => self.open_folder(),
            AppEvent::Quit => self.quit(),
            AppEvent::Tick(seconds) => self.on_tick(seconds),
        }
    }

    fn start_recording(&self) {
        if self.state.get() != UiState::Idle {
            return;
        }
        if !self.deps_ok.get() {
            self.toast(&self.i18n.borrow().t("no_gst"), 8);
            return;
        }
        logging::log("starting the portal capture");
        self.portal_closed.set(false);
        self.set_state(UiState::WaitingPortal);
        self.service.start_capture();
    }

    fn on_portal_ready(&self, info: CaptureInfo) {
        logging::log("portal stream is ready");
        if self.state.get() != UiState::WaitingPortal {
            return;
        }
        let position = info.position;
        let size = info.size;
        let mode = self.effective_capture_mode();
        let monitor = monitor_for_capture(position, size);
        *self.recording_monitor.borrow_mut() = monitor.clone();
        *self.capture.borrow_mut() = Some(info);
        self.settings_window.set_visible(false);
        self.window.set_visible(false);

        if mode == CaptureMode::Area {
            self.set_state(UiState::SelectingArea);
            let i18n = self.i18n.borrow().clone();
            let weak = self.weak();
            if let Some(monitor) = monitor {
                // Wait for the compositor to actually remove the main window
                // from the screen before taking the preview frame, otherwise
                // our own window would be part of the frozen background.
                glib::timeout_add_local_once(Duration::from_millis(350), move || {
                    let Some(this) = weak.upgrade() else { return };
                    if this.state.get() != UiState::SelectingArea {
                        return;
                    }
                    let preview = {
                        let capture = this.capture.borrow();
                        capture.as_ref().and_then(crate::preview::grab)
                    };
                    let inner = this.weak();
                    region::select_area(
                        &this.app,
                        &monitor,
                        position,
                        size,
                        preview,
                        &i18n,
                        move |selection| {
                            if let Some(this) = inner.upgrade() {
                                match selection {
                                    Some(rect) => this.start_pipeline(Some(rect)),
                                    None => this.cancel_selection(true),
                                }
                            }
                        },
                    );
                });
            } else {
                self.cancel_selection(false);
                self.toast(
                    &self
                        .i18n
                        .borrow()
                        .t("portal_failed")
                        .replace("{error}", "no display"),
                    8,
                );
            }
        } else {
            self.start_pipeline(None);
        }
    }

    fn start_pipeline(&self, selection: Option<Rect>) {
        let capture_ref = self.capture.borrow();
        let Some(capture) = capture_ref.as_ref() else {
            drop(capture_ref);
            self.cancel_selection(false);
            return;
        };

        let stream_size = capture.size.or_else(|| {
            self.recording_monitor.borrow().as_ref().map(|monitor| {
                let geometry = monitor.geometry();
                (geometry.width() as u32, geometry.height() as u32)
            })
        });
        let Some(stream_size) = stream_size else {
            self.cancel_selection(false);
            return;
        };
        let stream_position = capture.position.unwrap_or((0, 0));
        let crop = if let Some(selection) = selection {
            match crop_for_selection(selection, stream_position, stream_size) {
                Some(crop) => crop,
                None => {
                    self.cancel_selection(false);
                    return;
                }
            }
        } else {
            Crop::NONE
        };
        let dir = self.recordings_dir();
        let prefix = self.i18n.borrow().t("filename_prefix");
        let final_path = paths::recording_path(&dir, &prefix, chrono::Local::now());
        if let Err(error) = std::fs::create_dir_all(&dir) {
            self.toast(
                &self
                    .i18n
                    .borrow()
                    .tf("folder_error", &[("error", error.to_string())]),
                8,
            );
            self.cancel_selection(false);
            return;
        }
        *self.recording_path.borrow_mut() = Some(final_path.clone());

        let config = RecorderConfig {
            capture,
            audio_source: self.effective_audio_source(),
            quality: self.effective_quality(),
            crop,
            stream_size,
            final_path: final_path.clone(),
        };
        let started = Recorder::start(config, self.event_tx.clone());
        drop(capture_ref);
        match started {
            Ok((recorder, audio_warning)) => {
                *self.recorder.borrow_mut() = Some(recorder);
                self.set_state(UiState::Starting);
                if let Some(error) = audio_warning {
                    logging::log(format!("recording without audio: {error}"));
                    self.notify_audio_fallback();
                }
            }
            Err(error) => {
                eprintln!("record-screen: cannot start recording: {error}");
                let _ = std::fs::remove_file(final_path.with_extension("mp4.part"));
                *self.recording_path.borrow_mut() = None;
                self.finish_without_recorder(Some(error));
            }
        }
    }

    fn on_pipeline_playing(&self) {
        logging::log("pipeline is playing");
        if self.state.get() != UiState::Starting {
            return;
        }
        self.set_state(UiState::Recording);
        self.last_tick.set(0);
        let i18n = self.i18n.borrow().clone();
        let monitor = self.recording_monitor.borrow().clone();
        let indicator = Indicator::show(&self.app, monitor.as_ref(), &i18n, self.event_tx.clone());
        *self.indicator.borrow_mut() = Some(indicator);
        self.update_tray();
        self.settings_window.set_visible(false);
        self.window.set_visible(false);

        if let Some(seconds) = self.run.borrow().duration {
            let weak = self.weak();
            glib::timeout_add_seconds_local(seconds.min(u32::MAX as u64) as u32, move || {
                if let Some(this) = weak.upgrade() {
                    this.stop_recording();
                }
                glib::ControlFlow::Break
            });
        }
    }

    fn on_tick(&self, seconds: u64) {
        if !matches!(self.state.get(), UiState::Recording | UiState::Stopping) {
            return;
        }
        if seconds == self.last_tick.get() {
            return;
        }
        self.last_tick.set(seconds);
        let elapsed = format_elapsed(seconds);
        if let Some(indicator) = self.indicator.borrow().as_ref() {
            indicator.tick();
        }
        if self.state.get() == UiState::Recording {
            self.record_label.set_text(
                &self
                    .i18n
                    .borrow()
                    .tf("tray_recording", &[("time", elapsed.clone())]),
            );
        }
        self.update_tray();
    }

    fn stop_recording(&self) {
        logging::log(format!("stop requested in state {:?}", self.state.get()));
        match self.state.get() {
            UiState::WaitingPortal => {
                self.service.close_capture();
                *self.capture.borrow_mut() = None;
                self.set_state(UiState::Idle);
                self.reveal();
            }
            UiState::SelectingArea => {
                self.cancel_selection(true);
            }
            UiState::Starting | UiState::Recording => {
                self.set_state(UiState::Stopping);
                let result = self
                    .recorder
                    .borrow()
                    .as_ref()
                    .map(Recorder::stop)
                    .unwrap_or_else(|| Err("recorder is not ready".to_string()));
                if let Err(error) = result {
                    self.on_pipeline_error(error);
                    return;
                }
                self.arm_stop_timeout();
            }
            _ => {}
        }
    }

    fn arm_stop_timeout(&self) {
        if let Some(timeout) = self.stop_timeout.borrow_mut().take() {
            timeout.remove();
        }
        let weak = self.weak();
        let timeout = glib::timeout_add_seconds_local(20, move || {
            if let Some(this) = weak.upgrade() {
                if this.state.get() == UiState::Stopping && this.recorder.borrow().is_some() {
                    this.on_pipeline_error("timed out while finalizing the MP4 file".to_string());
                }
            }
            glib::ControlFlow::Break
        });
        *self.stop_timeout.borrow_mut() = Some(timeout);
    }

    fn on_pipeline_eos(&self) {
        if !matches!(
            self.state.get(),
            UiState::Recording | UiState::Stopping | UiState::Starting
        ) {
            return;
        }
        self.remove_stop_timeout();
        let result = self
            .recorder
            .borrow_mut()
            .take()
            .map(|recorder| recorder.finish());
        self.close_capture();
        self.stop_indicator();
        self.set_state(UiState::Idle);
        self.recording_monitor.borrow_mut().take();

        match result {
            Some((Some(path), None)) => {
                *self.recording_path.borrow_mut() = None;
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                self.reveal();
                self.toast(
                    &self.i18n.borrow().tf("saved_toast", &[("filename", name)]),
                    6,
                );
                self.notify_saved(&path);
            }
            Some((path, error)) => {
                *self.recording_path.borrow_mut() = None;
                self.reveal();
                let text = match (path, error) {
                    (Some(path), _) => self
                        .i18n
                        .borrow()
                        .tf("partial_saved", &[("path", path.display().to_string())]),
                    (None, Some(error)) => self
                        .i18n
                        .borrow()
                        .tf("pipeline_failed", &[("error", error)]),
                    (None, None) => self.i18n.borrow().t("nothing_recorded"),
                };
                self.toast(&text, 8);
            }
            None => {}
        }

        self.after_recording_finished();
    }

    fn on_pipeline_error(&self, error: String) {
        // Closing the portal session from GNOME Shell's screen-sharing
        // indicator destroys the PipeWire node, which makes pipewiresrc fail
        // with not-negotiated. Everything written to the MP4 so far is still
        // valid, so finish it the same way a normal stop would.
        if self.portal_closed.get() || self.state.get() == UiState::Stopping {
            logging::log(format!("pipeline error while stopping: {error}"));
            self.on_pipeline_eos();
            return;
        }

        self.remove_stop_timeout();
        let result = self
            .recorder
            .borrow_mut()
            .take()
            .map(|recorder| recorder.finish());
        self.close_capture();
        self.stop_indicator();
        self.set_state(UiState::Idle);
        self.recording_monitor.borrow_mut().take();
        *self.recording_path.borrow_mut() = None;
        self.reveal();

        let text = match result {
            Some((Some(path), _)) => self
                .i18n
                .borrow()
                .tf("partial_saved", &[("path", path.display().to_string())]),
            _ => self
                .i18n
                .borrow()
                .tf("pipeline_failed", &[("error", error)]),
        };
        self.toast(&text, 10);
        self.after_recording_finished();
    }

    fn finish_without_recorder(&self, error: Option<String>) {
        self.remove_stop_timeout();
        self.close_capture();
        self.stop_indicator();
        self.set_state(UiState::Idle);
        self.recording_monitor.borrow_mut().take();
        *self.recording_path.borrow_mut() = None;
        self.reveal();
        if let Some(error) = error {
            let text = self
                .i18n
                .borrow()
                .tf("pipeline_failed", &[("error", error)]);
            self.toast(&text, 10);
        }
        self.after_recording_finished();
    }

    fn after_recording_finished(&self) {
        self.update_tray();
        if self.pending_quit.get() {
            self.app.quit();
        }
    }

    fn cancel_selection(&self, cancelled: bool) {
        self.service.close_capture();
        *self.capture.borrow_mut() = None;
        self.set_state(UiState::Idle);
        self.reveal();
        if cancelled {
            let text = self.i18n.borrow().t("portal_cancelled");
            self.toast(&text, 4);
        }
    }

    fn on_portal_closed(&self) {
        logging::log(format!(
            "portal session closed in state {:?}",
            self.state.get()
        ));
        self.portal_closed.set(true);
        match self.state.get() {
            UiState::Starting | UiState::Recording => self.stop_recording(),
            UiState::SelectingArea => self.cancel_selection(false),
            _ => {}
        }
    }

    fn on_portal_failed(&self, message: String, cancelled: bool) {
        logging::log(format!(
            "portal failed: {message} (cancelled={cancelled}, state={:?})",
            self.state.get()
        ));
        if self.state.get() != UiState::WaitingPortal {
            return;
        }
        self.set_state(UiState::Idle);
        self.reveal();
        let text = if cancelled {
            self.i18n.borrow().t("portal_cancelled")
        } else {
            self.i18n
                .borrow()
                .tf("portal_failed", &[("error", message)])
        };
        self.toast(&text, 8);
    }

    fn close_capture(&self) {
        self.service.close_capture();
        let capture = self.capture.borrow_mut().take();
        drop(capture);
    }

    fn stop_indicator(&self) {
        if let Some(indicator) = self.indicator.borrow_mut().take() {
            indicator.close();
        }
    }

    fn remove_stop_timeout(&self) {
        if let Some(timeout) = self.stop_timeout.borrow_mut().take() {
            timeout.remove();
        }
    }

    fn set_state(&self, state: UiState) {
        logging::log(format!("state: {:?} -> {state:?}", self.state.get()));
        self.state.set(state);
        self.update_state_ui();
    }

    fn update_state_ui(&self) {
        let state = self.state.get();
        let i18n = self.i18n.borrow();
        let (label, hint) = match state {
            UiState::Idle => (
                i18n.t("record"),
                if self.effective_capture_mode() == CaptureMode::Area {
                    i18n.t("record_hint_area")
                } else {
                    i18n.t("record_hint")
                },
            ),
            UiState::WaitingPortal => (i18n.t("waiting_for_screen"), i18n.t("record_hint")),
            UiState::SelectingArea => (i18n.t("waiting_for_area"), i18n.t("record_hint_area")),
            UiState::Starting => (i18n.t("starting"), i18n.t("saved_folder_hint")),
            UiState::Recording => (
                i18n.tf(
                    "tray_recording",
                    &[("time", format_elapsed(self.last_tick.get()))],
                ),
                i18n.t("saved_folder_hint"),
            ),
            UiState::Stopping => (i18n.t("stop_recording"), i18n.t("saved_folder_hint")),
        };
        self.record_label.set_text(&label);
        if !self.deps_ok.get() {
            self.hint_label.set_text(&i18n.t("no_gst"));
        } else {
            self.hint_label.set_text(&hint);
        }
        let enabled = state == UiState::Idle && self.deps_ok.get();
        self.record_button.set_sensitive(enabled);
        self.record_action.set_enabled(enabled);
        self.capture_row.set_sensitive(state == UiState::Idle);
        self.audio_row.set_sensitive(state == UiState::Idle);
        self.quality_row.set_sensitive(state == UiState::Idle);
    }

    fn update_tray(&self) {
        let Some(handle) = self.tray_handle.as_ref() else {
            return;
        };
        let recording = matches!(
            self.state.get(),
            UiState::Recording | UiState::Stopping | UiState::Starting
        );
        let elapsed = format_elapsed(self.last_tick.get());
        tray::update(
            handle,
            TrayLabels::from_i18n(&self.i18n.borrow()),
            recording,
            elapsed,
        );
    }

    fn update_format_subtitle(&self) {
        let i18n = self.i18n.borrow();
        let bitrate = (self.effective_quality().bitrate() / 1000).to_string();
        let key = if self.effective_audio_source() == AudioSource::None {
            "format_value_no_audio"
        } else {
            "format_value"
        };
        self.format_row
            .set_subtitle(&i18n.tf(key, &[("bitrate", bitrate)]));
    }

    fn retranslate(&self) {
        self.updating.set(true);
        let i18n = self.i18n.borrow();
        self.window.set_title(Some(&i18n.t("window_title")));
        // Group titles are rendered as Pango markup, so escape user-editable
        // translation text before handing it over.
        self.capture_row.set_title(&i18n.t("capture_mode"));
        self.audio_row.set_title(&i18n.t("audio_source"));
        self.quality_row.set_title(&i18n.t("quality"));
        self.format_row.set_title(&i18n.t("format_row"));
        self.update_format_subtitle();

        self.settings_window.set_title(Some(&i18n.t("settings")));
        self.settings_group_files
            .set_title(&glib::markup_escape_text(&i18n.t("group_saving")));
        self.settings_save_row.set_title(&i18n.t("save_folder"));
        self.settings_save_row
            .set_subtitle(&paths::display_path(&self.recordings_dir()));
        self.settings_folder_button
            .set_tooltip_text(Some(&i18n.t("choose_folder")));
        self.settings_group_interface
            .set_title(&glib::markup_escape_text(&i18n.t("group_interface")));
        self.settings_appearance_row
            .set_title(&i18n.t("appearance"));
        self.settings_language_row.set_title(&i18n.t("language"));

        let capture_labels = [
            i18n.t("capture_mode_fullscreen"),
            i18n.t("capture_mode_area"),
        ];
        let audio_labels = [
            i18n.t("audio_microphone"),
            i18n.t("audio_system"),
            i18n.t("audio_none"),
        ];
        let quality_labels = [
            i18n.t("quality_high"),
            i18n.t("quality_standard"),
            i18n.t("quality_economy"),
        ];
        let appearance_labels = [
            i18n.t("appearance_system"),
            i18n.t("appearance_light"),
            i18n.t("appearance_dark"),
        ];
        let language_labels = [
            i18n.t("language_system"),
            i18n.t("language_english"),
            i18n.t("language_russian"),
            i18n.t("language_chinese"),
            i18n.t("language_spanish"),
            i18n.t("language_french"),
            i18n.t("language_german"),
        ];

        let capture_index = match self.effective_capture_mode() {
            CaptureMode::Fullscreen => 0,
            CaptureMode::Area => 1,
        };
        let audio_index = match self.effective_audio_source() {
            AudioSource::Microphone => 0,
            AudioSource::System => 1,
            AudioSource::None => 2,
        };
        let quality_index = match self.effective_quality() {
            VideoQuality::High => 0,
            VideoQuality::Standard => 1,
            VideoQuality::Economy => 2,
        };
        let appearance_index = match self.settings.borrow().appearance {
            Appearance::System => 0,
            Appearance::Light => 1,
            Appearance::Dark => 2,
        };
        let language_index = I18n::language_index(self.effective_language());

        apply_combo(
            &self.capture_row,
            &capture_labels
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            capture_index,
        );
        apply_combo(
            &self.audio_row,
            &audio_labels.iter().map(String::as_str).collect::<Vec<_>>(),
            audio_index,
        );
        apply_combo(
            &self.quality_row,
            &quality_labels
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            quality_index,
        );
        apply_combo(
            &self.settings_appearance_row,
            &appearance_labels
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            appearance_index,
        );
        apply_combo(
            &self.settings_language_row,
            &language_labels
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            language_index,
        );

        self.record_button.set_tooltip_text(Some(&i18n.t("record")));
        drop(i18n);

        self.rebuild_menu();
        self.update_state_ui();
        self.updating.set(false);
    }

    fn rebuild_menu(&self) {
        let i18n = self.i18n.borrow();
        let menu = gio::Menu::new();
        menu.append(Some(&i18n.t("open_folder")), Some("win.open-folder"));
        menu.append(
            Some(&i18n.t("edit_translations")),
            Some("win.edit-translations"),
        );
        menu.append(
            Some(&i18n.t("reload_translations")),
            Some("win.reload-translations"),
        );
        menu.append(Some(&i18n.t("settings")), Some("win.settings"));
        menu.append(Some(&i18n.t("about")), Some("win.about"));
        menu.append(Some(&i18n.t("quit")), Some("win.quit"));
        self.menu_button.set_menu_model(Some(&menu));
        self.menu_button.set_tooltip_text(Some(&i18n.t("menu")));
    }

    fn apply_appearance(&self) {
        let scheme = match self.settings.borrow().appearance {
            Appearance::System => adw::ColorScheme::Default,
            Appearance::Light => adw::ColorScheme::ForceLight,
            Appearance::Dark => adw::ColorScheme::ForceDark,
        };
        adw::StyleManager::default().set_color_scheme(scheme);
    }

    fn recordings_dir(&self) -> std::path::PathBuf {
        if let Some(output) = self.run.borrow().output.as_ref() {
            return output.clone();
        }
        recordings_dir_for(&self.settings.borrow(), self.i18n.borrow().lang())
    }

    fn choose_save_folder(&self) {
        let current = self.recordings_dir();
        let _ = std::fs::create_dir_all(&current);
        // GtkFileDialog was introduced in GTK 4.10; Debian 12 has GTK 4.8,
        // where GtkFileChooserDialog is the available API.
        let dialog = gtk::FileChooserDialog::new(
            Some(&self.i18n.borrow().t("choose_folder")),
            Some(&self.settings_window),
            gtk::FileChooserAction::SelectFolder,
            &[
                (&self.i18n.borrow().t("cancel"), gtk::ResponseType::Cancel),
                (&self.i18n.borrow().t("select"), gtk::ResponseType::Accept),
            ],
        );
        dialog.set_modal(true);
        let _ = dialog.set_current_folder(Some(&gio::File::for_path(&current)));

        let weak = self.weak();
        dialog.connect_response(move |dialog, response| {
            let path = if response == gtk::ResponseType::Accept {
                dialog.file().and_then(|file| file.path())
            } else {
                None
            };
            dialog.close();
            let Some(path) = path else {
                return;
            };
            let Some(this) = weak.upgrade() else {
                return;
            };
            this.run.borrow_mut().output = None;
            this.settings.borrow_mut().save_folder = Some(path.to_string_lossy().to_string());
            if let Err(error) = this.settings.borrow().save() {
                let text = this
                    .i18n
                    .borrow()
                    .tf("settings_error", &[("error", error.to_string())]);
                this.settings_toast(&text, 8);
                return;
            }
            this.settings_save_row
                .set_subtitle(&paths::display_path(&path));
            let text = this.i18n.borrow().tf(
                "save_folder_changed",
                &[("path", paths::display_path(&path))],
            );
            this.settings_toast(&text, 4);
        });
        dialog.present();
    }

    fn open_folder(&self) {
        let dir = self.recordings_dir();
        if let Err(error) = std::fs::create_dir_all(&dir) {
            let text = self
                .i18n
                .borrow()
                .tf("folder_error", &[("error", error.to_string())]);
            self.toast(&text, 8);
            return;
        }
        let uri = gio::File::for_path(&dir).uri();
        if let Err(error) =
            gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>)
        {
            self.toast(&error.to_string(), 8);
        }
    }

    fn edit_translations(&self) {
        match ensure_user_locales() {
            Ok(dir) => {
                let uri = gio::File::for_path(&dir).uri();
                let _ = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>);
                let text = self
                    .i18n
                    .borrow()
                    .tf("translations_ready", &[("path", dir.display().to_string())]);
                self.toast(&text, 8);
            }
            Err(error) => self.toast(&error.to_string(), 8),
        }
    }

    fn reload_translations(&self) {
        let language = self.effective_language();
        self.i18n.replace(I18n::load(language));
        self.retranslate();
        self.update_tray();
        let text = self.i18n.borrow().t("reload_done");
        self.toast(&text, 4);
    }

    fn open_settings(&self) {
        self.settings_window.present();
    }

    fn show_about(&self) {
        let i18n = self.i18n.borrow();
        // AdwAboutDialog is only available in libadwaita 1.5+. The plain
        // GtkAboutDialog covers the same fields and exists since GTK 4.0.
        // Do not set authors/documenters/artists here: GtkAboutDialog creates
        // its "Credits" tab only when at least one of them is present.
        let about = gtk::AboutDialog::builder()
            .program_name(i18n.t("app_name"))
            .logo_icon_name(APP_ID)
            .version(env!("CARGO_PKG_VERSION"))
            .comments(i18n.t("about_comments"))
            .license_type(gtk::License::MitX11)
            .modal(true)
            .transient_for(&self.window)
            .build();
        about.present();
    }

    fn quit(&self) {
        if self.state.get() == UiState::Idle {
            self.app.quit();
            return;
        }
        self.pending_quit.set(true);
        match self.state.get() {
            UiState::Recording | UiState::Starting => self.stop_recording(),
            UiState::WaitingPortal | UiState::SelectingArea => self.app.quit(),
            UiState::Stopping => {}
            UiState::Idle => self.app.quit(),
        }
    }

    fn toast(&self, text: &str, seconds: u32) {
        let toast = adw::Toast::new(text);
        toast.set_timeout(seconds);
        self.toast_overlay.add_toast(toast);
    }

    fn settings_toast(&self, text: &str, seconds: u32) {
        let toast = adw::Toast::new(text);
        toast.set_timeout(seconds);
        self.settings_toast.add_toast(toast);
    }

    fn notify_audio_fallback(&self) {
        let i18n = self.i18n.borrow();
        let notification = gio::Notification::new(&i18n.t("notification_audio_title"));
        notification.set_body(Some(&i18n.t("notification_audio_body")));
        self.app
            .send_notification(Some("record-screen-audio"), &notification);
    }

    fn notify_saved(&self, path: &std::path::Path) {
        let i18n = self.i18n.borrow();
        let notification = gio::Notification::new(&i18n.t("notification_saved"));
        notification.set_body(Some(
            &i18n.tf("notification_body", &[("path", path.display().to_string())]),
        ));
        notification.set_default_action_and_target_value(
            "app.open-recording",
            Some(&path.to_string_lossy().to_string().to_variant()),
        );
        self.app
            .send_notification(Some("record-screen-saved"), &notification);
    }
}

/// Ask the desktop file manager to show the file (selected). Falls back to
/// opening its folder when the `org.freedesktop.FileManager1` service is
/// unavailable.
fn reveal_in_file_manager(path: &std::path::Path) {
    let uri = gio::File::for_path(path).uri();
    let shown = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>)
        .and_then(|connection| {
            connection.call_sync(
                Some("org.freedesktop.FileManager1"),
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1",
                "ShowItems",
                Some(&(vec![uri.to_string()], String::new()).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                3_000,
                None::<&gio::Cancellable>,
            )
        })
        .is_ok();
    if shown {
        return;
    }
    let folder = path.parent().unwrap_or(path);
    let _ = gio::AppInfo::launch_default_for_uri(
        &gio::File::for_path(folder).uri(),
        None::<&gio::AppLaunchContext>,
    );
}

fn apply_combo(row: &adw::ComboRow, labels: &[&str], selected: u32) {
    let model = gtk::StringList::new(labels);
    row.set_model(Some(&model));
    row.set_selected(selected);
}

fn monitor_for_capture(
    position: Option<(i32, i32)>,
    size: Option<(u32, u32)>,
) -> Option<gtk::gdk::Monitor> {
    let display = gtk::gdk::Display::default()?;
    let monitors = display.monitors();
    let count = monitors.n_items();
    let mut first = None;

    for index in 0..count {
        let Some(item) = monitors.item(index) else {
            continue;
        };
        let Ok(monitor) = item.downcast::<gtk::gdk::Monitor>() else {
            continue;
        };
        if first.is_none() {
            first = Some(monitor.clone());
        }
        let geometry = monitor.geometry();
        if let Some((x, y)) = position {
            if geometry.x() == x && geometry.y() == y {
                return Some(monitor);
            }
        }
        if let (Some((x, y)), Some((width, height))) = (position, size) {
            let center_x = x + width as i32 / 2;
            let center_y = y + height as i32 / 2;
            if center_x >= geometry.x()
                && center_x < geometry.x() + geometry.width()
                && center_y >= geometry.y()
                && center_y < geometry.y() + geometry.height()
            {
                return Some(monitor);
            }
        }
    }
    first
}

fn gstreamer_ready(audio: bool) -> bool {
    let video = [
        "pipewiresrc",
        "videoconvert",
        "videoscale",
        "videocrop",
        "videorate",
        "x264enc",
        "h264parse",
        "mp4mux",
        "filesink",
        "pngenc",
    ]
    .iter()
    .all(|name| gst::ElementFactory::find(name).is_some());
    let audio = !audio
        || (["pulsesrc", "aacparse"]
            .iter()
            .all(|name| gst::ElementFactory::find(name).is_some())
            && crate::recorder::aac_encoder_name().is_some());
    video && audio
}

thread_local! {
    static MAIN_WINDOW: RefCell<Option<Rc<MainWindow>>> = const { RefCell::new(None) };
    static PENDING_OPTIONS: RefCell<Option<RunOptions>> = const { RefCell::new(None) };
}

fn current_window() -> Option<Rc<MainWindow>> {
    MAIN_WINDOW.with(|slot| slot.borrow().clone())
}

fn request_command(app: &adw::Application, options: RunOptions) {
    PENDING_OPTIONS.with(|slot| *slot.borrow_mut() = Some(options));
    app.activate();
}

/// Entry point for the GApplication `activate` signal. Consumes the options
/// left by a command-line invocation, if any.
pub fn show_main_window(app: &adw::Application) {
    let options = PENDING_OPTIONS
        .with(|slot| slot.borrow_mut().take())
        .unwrap_or_default();
    ensure_main_window(app, options);
}

fn ensure_main_window(app: &adw::Application, options: RunOptions) {
    if let Some(window) = current_window() {
        window.apply_run_options(&options);
        if !options.hidden {
            window.present();
        }
        if options.command == Command::Start {
            window.schedule_start();
        }
        return;
    }

    let window = MainWindow::new(app, options.clone());
    if !options.hidden {
        window.present();
    }
    MAIN_WINDOW.with(|slot| *slot.borrow_mut() = Some(window.clone()));
    if options.command == Command::Start {
        window.schedule_start();
    }
}

/// Handle an invocation forwarded by GApplication. This runs in the primary
/// instance, so `--start`, `--stop` and `--toggle` also work when the window is
/// already hidden in the tray.
pub fn dispatch_command_line(
    app: &adw::Application,
    command_line: &gio::ApplicationCommandLine,
    cli: Cli,
) -> glib::ExitCode {
    let options = cli.run_options();
    match options.command {
        Command::Stop => {
            if let Some(window) = current_window() {
                window.stop_recording();
            } else {
                eprintln!("record-screen: no recording is running");
                if !command_line.is_remote() {
                    app.quit();
                }
            }
            glib::ExitCode::SUCCESS
        }
        Command::Toggle => {
            if let Some(window) = current_window() {
                window.toggle_with_options(options);
            } else {
                request_command(app, options);
            }
            glib::ExitCode::SUCCESS
        }
        Command::Start | Command::Show => {
            request_command(app, options);
            glib::ExitCode::SUCCESS
        }
    }
}
