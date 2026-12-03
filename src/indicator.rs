use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use gtk::prelude::*;

use crate::events::AppEvent;
use crate::i18n::I18n;
use crate::layer_shell;
use crate::utils::format_elapsed;

/// Small always-on-top recording pill with a timer and a square stop button,
/// modelled after GNOME Shell's own recording indicator.
pub struct Indicator {
    window: gtk::Window,
    time_label: gtk::Label,
    timeout: RefCell<Option<glib::SourceId>>,
    started: Instant,
}

impl Indicator {
    pub fn show(
        app: &adw::Application,
        monitor: Option<&gtk::gdk::Monitor>,
        i18n: &I18n,
        event_tx: Sender<AppEvent>,
    ) -> Self {
        let window = gtk::Window::new();
        window.set_application(Some(app));
        window.set_title(Some(&i18n.t("app_name")));
        window.set_decorated(false);
        window.set_resizable(false);
        window.set_hide_on_close(true);
        window.add_css_class("indicator-window");

        // GNOME Shell does not implement wlr-layer-shell. There the recording
        // controls live in the tray label and in GNOME's own screen-sharing
        // indicator, so presenting a normal window would only place an
        // invisible pill behind other windows.
        let use_layer_shell = layer_shell::is_supported();
        if use_layer_shell {
            layer_shell::set_layer(&window, layer_shell::Layer::Overlay);
            layer_shell::set_anchor(&window, layer_shell::Edge::Top, true);
            layer_shell::set_anchor(&window, layer_shell::Edge::Left, true);
            layer_shell::set_anchor(&window, layer_shell::Edge::Right, false);
            layer_shell::set_anchor(&window, layer_shell::Edge::Bottom, false);
            layer_shell::set_exclusive_zone(&window, 0);
            layer_shell::set_keyboard_mode(&window, layer_shell::KeyboardMode::None);
            layer_shell::set_namespace(&window, "record-screen-indicator");
            layer_shell::set_margin(&window, layer_shell::Edge::Top, 10);
            if let Some(monitor) = monitor {
                layer_shell::set_monitor(&window, monitor);
            }
        }

        let content = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        content.add_css_class("recording-pill");
        content.set_valign(gtk::Align::Center);

        let dot = gtk::Label::new(Some("●"));
        dot.add_css_class("recording-dot");

        let time_label = gtk::Label::new(Some("00:00"));
        time_label.add_css_class("recording-time");

        let stop = gtk::Button::new();
        stop.add_css_class("stop-button");
        stop.set_tooltip_text(Some(&i18n.t("stop_recording")));
        // GtkButton already exposes the "button" accessible role. The
        // set_accessible_role() setter only exists since GTK 4.10.
        stop.set_child(Some(
            &gtk::Image::from_icon_name("media-playback-stop-symbolic"),
        ));
        {
            let event_tx = event_tx.clone();
            stop.connect_clicked(move |_| {
                let _ = event_tx.send(AppEvent::Stop);
            });
        }

        content.append(&dot);
        content.append(&time_label);
        content.append(&stop);
        window.set_child(Some(&content));

        let started = Instant::now();
        let timeout_label = time_label.clone();
        let timeout_tx = event_tx;
        let timeout = glib::timeout_add_local(Duration::from_millis(250), move || {
            let seconds = started.elapsed().as_secs();
            timeout_label.set_text(&format_elapsed(seconds));
            let _ = timeout_tx.send(AppEvent::Tick(seconds));
            glib::ControlFlow::Continue
        });

        if use_layer_shell {
            window.present();
        }

        if use_layer_shell {
            if let Some(monitor) = monitor.cloned() {
                let win = window.clone();
                glib::timeout_add_local_once(Duration::from_millis(100), move || {
                    let geometry = monitor.geometry();
                    let width = win.width();
                    let margin = ((geometry.width() - width) / 2).max(0);
                    layer_shell::set_margin(&win, layer_shell::Edge::Left, margin);
                });
            }
        }

        Self {
            window,
            time_label,
            timeout: RefCell::new(Some(timeout)),
            started,
        }
    }

    pub fn elapsed_seconds(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    pub fn tick(&self) {
        self.time_label
            .set_text(&format_elapsed(self.elapsed_seconds()));
    }

    pub fn close(&self) {
        if let Some(timeout) = self.timeout.borrow_mut().take() {
            timeout.remove();
        }
        self.window.destroy();
    }
}
