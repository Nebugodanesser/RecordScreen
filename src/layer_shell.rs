//! Minimal FFI bindings for libgtk4-layer-shell. The library is the standard
//! way for a GTK application to place a small window on top of the GNOME Shell
//! UI without taking focus. When it is not available (for example under X11 or
//! a compositor without wlr-layer-shell), the application falls back to normal
//! GTK windows.
//!
//! The library is loaded at runtime so that building and running the program
//! does not require libgtk4-layer-shell to be installed. Distributions such as
//! Ubuntu 24.04 do not ship it.

use std::ffi::{CString, c_char, c_void};
use std::ptr;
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

type GtkLayerIsSupported = unsafe extern "C" fn() -> glib::ffi::gboolean;
type GtkLayerInitForWindow = unsafe extern "C" fn(window: *mut gtk::ffi::GtkWindow);
type GtkLayerSetLayer = unsafe extern "C" fn(window: *mut gtk::ffi::GtkWindow, layer: i32);
type GtkLayerSetAnchor =
    unsafe extern "C" fn(window: *mut gtk::ffi::GtkWindow, edge: i32, anchor: glib::ffi::gboolean);
type GtkLayerSetMargin =
    unsafe extern "C" fn(window: *mut gtk::ffi::GtkWindow, edge: i32, margin: i32);
type GtkLayerSetKeyboardMode = unsafe extern "C" fn(window: *mut gtk::ffi::GtkWindow, mode: i32);
type GtkLayerSetNamespace =
    unsafe extern "C" fn(window: *mut gtk::ffi::GtkWindow, namespace: *const c_char);
type GtkLayerSetMonitor =
    unsafe extern "C" fn(window: *mut gtk::ffi::GtkWindow, monitor: *mut gtk::gdk::ffi::GdkMonitor);
type GtkLayerSetExclusiveZone = unsafe extern "C" fn(window: *mut gtk::ffi::GtkWindow, zone: i32);

struct Api {
    // Kept alive for the lifetime of the process.
    _handle: *mut c_void,
    is_supported: GtkLayerIsSupported,
    init_for_window: GtkLayerInitForWindow,
    set_layer: GtkLayerSetLayer,
    set_anchor: GtkLayerSetAnchor,
    set_margin: GtkLayerSetMargin,
    set_keyboard_mode: GtkLayerSetKeyboardMode,
    set_namespace: GtkLayerSetNamespace,
    set_monitor: GtkLayerSetMonitor,
    set_exclusive_zone: GtkLayerSetExclusiveZone,
}

// The handle is only read after initialisation and the function pointers are
// safe to call from any thread that owns the corresponding GTK object.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

static API: OnceLock<Option<Api>> = OnceLock::new();

unsafe fn load_api() -> Option<Api> {
    let candidates = [c"libgtk4-layer-shell.so.0", c"libgtk4-layer-shell.so"];

    let mut handle = ptr::null_mut();
    for name in candidates {
        handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        if !handle.is_null() {
            break;
        }
    }
    if handle.is_null() {
        return None;
    }

    macro_rules! symbol {
        ($name:literal, $ty:ty) => {{
            let symbol = unsafe { libc::dlsym(handle, $name.as_ptr()) };
            if symbol.is_null() {
                unsafe { libc::dlclose(handle) };
                return None;
            }
            unsafe { std::mem::transmute::<*mut c_void, $ty>(symbol) }
        }};
    }

    Some(Api {
        _handle: handle,
        is_supported: symbol!(c"gtk_layer_is_supported", GtkLayerIsSupported),
        init_for_window: symbol!(c"gtk_layer_init_for_window", GtkLayerInitForWindow),
        set_layer: symbol!(c"gtk_layer_set_layer", GtkLayerSetLayer),
        set_anchor: symbol!(c"gtk_layer_set_anchor", GtkLayerSetAnchor),
        set_margin: symbol!(c"gtk_layer_set_margin", GtkLayerSetMargin),
        set_keyboard_mode: symbol!(c"gtk_layer_set_keyboard_mode", GtkLayerSetKeyboardMode),
        set_namespace: symbol!(c"gtk_layer_set_namespace", GtkLayerSetNamespace),
        set_monitor: symbol!(c"gtk_layer_set_monitor", GtkLayerSetMonitor),
        set_exclusive_zone: symbol!(c"gtk_layer_set_exclusive_zone", GtkLayerSetExclusiveZone),
    })
}

fn api() -> Option<&'static Api> {
    API.get_or_init(|| unsafe { load_api() }).as_ref()
}

pub fn is_supported() -> bool {
    api().is_some_and(|api| unsafe { (api.is_supported)() != 0 })
}

pub fn init_for_window(window: &gtk::Window) {
    if let Some(api) = api() {
        unsafe {
            (api.init_for_window)(window.to_glib_none().0);
        }
    }
}

pub fn set_layer(window: &gtk::Window, layer: Layer) {
    if let Some(api) = api() {
        init_for_window(window);
        unsafe {
            (api.set_layer)(window.to_glib_none().0, layer as i32);
        }
    }
}

pub fn set_anchor(window: &gtk::Window, edge: Edge, anchor: bool) {
    if let Some(api) = api() {
        unsafe {
            (api.set_anchor)(window.to_glib_none().0, edge as i32, anchor as i32);
        }
    }
}

pub fn set_margin(window: &gtk::Window, edge: Edge, margin: i32) {
    if let Some(api) = api() {
        unsafe {
            (api.set_margin)(window.to_glib_none().0, edge as i32, margin);
        }
    }
}

pub fn set_keyboard_mode(window: &gtk::Window, mode: KeyboardMode) {
    if let Some(api) = api() {
        unsafe {
            (api.set_keyboard_mode)(window.to_glib_none().0, mode as i32);
        }
    }
}

pub fn set_namespace(window: &gtk::Window, namespace: &str) {
    if let (Some(api), Ok(namespace)) = (api(), CString::new(namespace)) {
        unsafe {
            (api.set_namespace)(window.to_glib_none().0, namespace.as_ptr());
        }
    }
}

pub fn set_monitor(window: &gtk::Window, monitor: &gtk::gdk::Monitor) {
    if let Some(api) = api() {
        unsafe {
            (api.set_monitor)(window.to_glib_none().0, monitor.to_glib_none().0);
        }
    }
}

pub fn set_exclusive_zone(window: &gtk::Window, zone: i32) {
    if let Some(api) = api() {
        unsafe {
            (api.set_exclusive_zone)(window.to_glib_none().0, zone);
        }
    }
}
