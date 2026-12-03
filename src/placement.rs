//! Workaround for GNOME's default window placement.
//!
//! On GNOME Wayland the compositor decides where a new toplevel window is
//! placed and GTK provides no API to request a position. Mutter has a
//! `center-new-windows` preference, but it is disabled by default on Ubuntu
//! 24.04. Temporarily enabling it while the main window is mapped lets the
//! compositor center the window; the previous value is restored immediately
//! afterwards.

use std::time::Duration;

use gtk::gio;
use gtk::gio::prelude::*;
use gtk::glib;

const SCHEMA_ID: &str = "org.gnome.mutter";
const KEY: &str = "center-new-windows";
const RESTORE_DELAY: Duration = Duration::from_millis(750);

/// Restores the `center-new-windows` preference when dropped.
pub struct CenterNewWindows {
    settings: gio::Settings,
    previous: bool,
}

impl CenterNewWindows {
    pub fn enable() -> Option<Self> {
        let source = gio::SettingsSchemaSource::default()?;
        let schema = source.lookup(SCHEMA_ID, true)?;
        if !schema.has_key(KEY) {
            return None;
        }

        let settings = gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None);
        let previous = settings.boolean(KEY);
        if previous {
            return None;
        }

        settings.set_boolean(KEY, true).ok()?;
        gio::Settings::sync();

        Some(Self { settings, previous })
    }

    /// Keep the preference enabled long enough for the compositor to place the
    /// window, then restore it. The timeout owns the guard, so dropping this
    /// value restores the previous setting.
    pub fn restore_after_delay(self) {
        glib::timeout_add_local_once(RESTORE_DELAY, move || drop(self));
    }
}

impl Drop for CenterNewWindows {
    fn drop(&mut self) {
        let _ = self.settings.set_boolean(KEY, self.previous);
        gio::Settings::sync();
    }
}
