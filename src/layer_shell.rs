//! Minimal FFI bindings for libgtk4-layer-shell. The library is the standard
//! way for a GTK application to place a small window on top of the GNOME Shell
//! UI without taking focus. When it is not available (for example under X11 or
//! a compositor without wlr-layer-shell), the application falls back to normal
//! GTK windows.

use std::ffi::CString;
use std::sync::OnceLock;

use glib::translate::ToGlibPtr;

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum Edge {
    Left = 0,
    Right = 1,
    Top = 2,
    Bottom = 3,
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum Layer {
    Background = 0,
    Bottom = 1,
    Top = 2,
    Overlay = 3,
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum KeyboardMode {
    None = 0,
    Exclusive = 1,
    OnDemand = 2,
}

#[link(name = "gtk4-layer-shell")]
unsafe extern "C" {
    fn gtk_layer_is_supported() -> glib::ffi::gboolean;
    fn gtk_layer_init_for_window(window: *mut gtk::ffi::GtkWindow);
    fn gtk_layer_set_layer(window: *mut gtk::ffi::GtkWindow, layer: i32);
    fn gtk_layer_set_anchor(
        window: *mut gtk::ffi::GtkWindow,
        edge: i32,
        anchor: glib::ffi::gboolean,
    );
    fn gtk_layer_set_margin(window: *mut gtk::ffi::GtkWindow, edge: i32, margin: i32);
    fn gtk_layer_set_keyboard_mode(window: *mut gtk::ffi::GtkWindow, mode: i32);
    fn gtk_layer_set_namespace(
        window: *mut gtk::ffi::GtkWindow,
        namespace: *const std::ffi::c_char,
    );
    fn gtk_layer_set_monitor(
        window: *mut gtk::ffi::GtkWindow,
        monitor: *mut gtk::gdk::ffi::GdkMonitor,
    );
    fn gtk_layer_set_exclusive_zone(window: *mut gtk::ffi::GtkWindow, zone: i32);
}

static SUPPORTED: OnceLock<bool> = OnceLock::new();

pub fn is_supported() -> bool {
    *SUPPORTED.get_or_init(|| unsafe { gtk_layer_is_supported() != 0 })
}

pub fn init_for_window(window: &gtk::Window) {
    unsafe {
        gtk_layer_init_for_window(window.to_glib_none().0);
    }
}

pub fn set_layer(window: &gtk::Window, layer: Layer) {
    init_for_window(window);
    unsafe {
        gtk_layer_set_layer(window.to_glib_none().0, layer as i32);
    }
}

pub fn set_anchor(window: &gtk::Window, edge: Edge, anchor: bool) {
    unsafe {
        gtk_layer_set_anchor(window.to_glib_none().0, edge as i32, anchor as i32);
    }
}

pub fn set_margin(window: &gtk::Window, edge: Edge, margin: i32) {
    unsafe {
        gtk_layer_set_margin(window.to_glib_none().0, edge as i32, margin);
    }
}

pub fn set_keyboard_mode(window: &gtk::Window, mode: KeyboardMode) {
    unsafe {
        gtk_layer_set_keyboard_mode(window.to_glib_none().0, mode as i32);
    }
}

pub fn set_namespace(window: &gtk::Window, namespace: &str) {
    if let Ok(namespace) = CString::new(namespace) {
        unsafe {
            gtk_layer_set_namespace(window.to_glib_none().0, namespace.as_ptr());
        }
    }
}

pub fn set_monitor(window: &gtk::Window, monitor: &gtk::gdk::Monitor) {
    unsafe {
        gtk_layer_set_monitor(window.to_glib_none().0, monitor.to_glib_none().0);
    }
}

pub fn set_exclusive_zone(window: &gtk::Window, zone: i32) {
    unsafe {
        gtk_layer_set_exclusive_zone(window.to_glib_none().0, zone);
    }
}
