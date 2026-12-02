use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{cairo, gdk};

use crate::i18n::I18n;
use crate::layer_shell;
use crate::utils::Rect;

struct SelectorState {
    monitor_geometry: Rect,
    bounds: Rect,
    preview: Option<cairo::ImageSurface>,
    selection: Option<Rect>,
    drag_start: Option<(f64, f64)>,
    finished: bool,
    on_done: Option<Box<dyn FnOnce(Option<Rect>)>>,
}

/// Fullscreen translucent overlay that lets the user drag out the recording
/// area. The callback receives a rectangle in global compositor coordinates, or
/// `None` if selection was cancelled.
pub fn select_area(
    app: &adw::Application,
    monitor: &gdk::Monitor,
    stream_position: Option<(i32, i32)>,
    stream_size: Option<(u32, u32)>,
    preview: Option<cairo::ImageSurface>,
    i18n: &I18n,
    on_done: impl FnOnce(Option<Rect>) + 'static,
) {
    let geometry = monitor.geometry();
    let monitor_geometry = Rect {
        x: geometry.x(),
        y: geometry.y(),
        width: geometry.width(),
        height: geometry.height(),
    };

    let bounds = match (stream_position, stream_size) {
        (Some((x, y)), Some((width, height))) => {
            let stream = Rect {
                x: x - monitor_geometry.x,
                y: y - monitor_geometry.y,
                width: width as i32,
                height: height as i32,
            };
            intersect(
                Rect {
                    x: 0,
                    y: 0,
                    width: monitor_geometry.width,
                    height: monitor_geometry.height,
                },
                stream,
            )
            .unwrap_or(monitor_geometry)
        }
        _ => monitor_geometry,
    };

    let state = Rc::new(RefCell::new(SelectorState {
        monitor_geometry,
        bounds,
        preview,
        selection: None,
        drag_start: None,
        finished: false,
        on_done: Some(Box::new(on_done)),
    }));

    let window = gtk::Window::new();
    window.set_application(Some(app));
    window.set_title(Some(&i18n.t("area_title")));
    window.set_decorated(false);
    // Do not call set_resizable(false) here: GTK then ignores the fullscreen
    // request and the window only covers the work area (the screen minus the
    // dock), which squeezes the preview. A resizable undecorated window does
    // cover the whole monitor.
    window.add_css_class("area-overlay-window");

    let use_layer_shell = layer_shell::is_supported();
    if use_layer_shell {
        layer_shell::set_layer(&window, layer_shell::Layer::Overlay);
        layer_shell::set_anchor(&window, layer_shell::Edge::Top, true);
        layer_shell::set_anchor(&window, layer_shell::Edge::Bottom, true);
        layer_shell::set_anchor(&window, layer_shell::Edge::Left, true);
        layer_shell::set_anchor(&window, layer_shell::Edge::Right, true);
        layer_shell::set_exclusive_zone(&window, 0);
        layer_shell::set_keyboard_mode(&window, layer_shell::KeyboardMode::Exclusive);
        layer_shell::set_namespace(&window, "record-screen-area");
        layer_shell::set_monitor(&window, monitor);
    } else {
        window.set_default_size(monitor_geometry.width, monitor_geometry.height);
        window.fullscreen();
    }

    let drawing = gtk::DrawingArea::new();
    drawing.set_hexpand(true);
    drawing.set_vexpand(true);
    drawing.set_focusable(true);
    drawing.set_cursor_from_name(Some("crosshair"));
    {
        let state = Rc::clone(&state);
        drawing.set_draw_func(move |_area, cr, width, height| {
            draw_overlay(cr, &state.borrow(), width as f64, height as f64);
        });
    }
    let dimensions = gtk::Label::new(None);
    dimensions.add_css_class("area-dimensions");
    dimensions.set_ellipsize(gtk::pango::EllipsizeMode::End);

    let cancel = gtk::Button::with_label(&i18n.t("cancel"));
    cancel.add_css_class("area-cancel-button");

    let start = gtk::Button::with_label(&i18n.t("area_record"));
    start.add_css_class("area-record-button");
    start.set_sensitive(false);

    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    toolbar.add_css_class("area-toolbar");
    toolbar.set_halign(gtk::Align::Center);
    toolbar.set_valign(gtk::Align::End);
    toolbar.set_margin_bottom(48);
    toolbar.append(&dimensions);
    toolbar.append(&cancel);
    toolbar.append(&start);

    let title = gtk::Label::new(Some(&i18n.t("area_title")));
    title.add_css_class("area-title");
    title.set_halign(gtk::Align::Start);

    let hint = gtk::Label::new(Some(&i18n.t("area_hint")));
    hint.add_css_class("record-hint");
    hint.set_halign(gtk::Align::Start);

    let hint_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    hint_box.set_halign(gtk::Align::Center);
    hint_box.set_valign(gtk::Align::Start);
    hint_box.set_margin_top(42);
    hint_box.set_can_target(false);
    hint_box.append(&title);
    hint_box.append(&hint);

    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&drawing));
    overlay.add_overlay(&hint_box);
    overlay.add_overlay(&toolbar);
    window.set_child(Some(&overlay));

    let gesture = gtk::GestureDrag::new();
    gesture.set_button(gdk::BUTTON_PRIMARY);
    {
        let state = Rc::clone(&state);
        let dimensions = dimensions.clone();
        let start = start.clone();
        let i18n = i18n.clone();
        let drawing = drawing.clone();
        gesture.connect_drag_begin(move |gesture, _x, _y| {
            if let Some((x, y)) = gesture.start_point() {
                let mut state = state.borrow_mut();
                state.drag_start = Some((x, y));
                state.selection = Some(Rect {
                    x: (x.round() as i32).clamp(0, state.bounds.width),
                    y: (y.round() as i32).clamp(0, state.bounds.height),
                    width: 0,
                    height: 0,
                });
                update_selection_ui(&state, &dimensions, &start, &i18n);
                drawing.queue_draw();
            }
        });
    }
    {
        let state = Rc::clone(&state);
        let dimensions = dimensions.clone();
        let start = start.clone();
        let i18n = i18n.clone();
        let drawing = drawing.clone();
        gesture.connect_drag_update(move |gesture, offset_x, offset_y| {
            let mut state = state.borrow_mut();
            if let Some((start_x, start_y)) = state.drag_start {
                let x = (start_x + offset_x).round() as i32;
                let y = (start_y + offset_y).round() as i32;
                state.selection = Some(clamp_normalized_rect(
                    start_x.round() as i32,
                    start_y.round() as i32,
                    x,
                    y,
                    state.bounds,
                ));
                update_selection_ui(&state, &dimensions, &start, &i18n);
                drawing.queue_draw();
            }
            let _ = gesture;
        });
    }
    {
        let state = Rc::clone(&state);
        let dimensions = dimensions.clone();
        let start = start.clone();
        let i18n = i18n.clone();
        let drawing = drawing.clone();
        gesture.connect_drag_end(move |_gesture, _offset_x, _offset_y| {
            let mut state = state.borrow_mut();
            if let Some(selection) = state.selection {
                if selection.width < 16 || selection.height < 16 {
                    state.selection = None;
                }
            }
            update_selection_ui(&state, &dimensions, &start, &i18n);
            drawing.queue_draw();
        });
    }
    drawing.add_controller(gesture);

    {
        let state = Rc::clone(&state);
        let window_clone = window.clone();
        cancel.connect_clicked(move |_| {
            finish(&state, &window_clone, None);
        });
    }
    {
        let state = Rc::clone(&state);
        let window_clone = window.clone();
        start.connect_clicked(move |_| {
            finish(&state, &window_clone, current_global_rect(&state));
        });
    }

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let state = Rc::clone(&state);
        let window_clone = window.clone();
        keys.connect_key_pressed(move |_, key, _keycode, _modifiers| {
            match key {
                gdk::Key::Escape => {
                    finish(&state, &window_clone, None);
                    glib::Propagation::Stop
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    if let Some(rect) = current_global_rect(&state) {
                        finish(&state, &window_clone, Some(rect));
                    }
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
    }
    window.add_controller(keys);

    {
        let state = Rc::clone(&state);
        let window_clone = window.clone();
        window.connect_close_request(move |_| {
            let already_finished = state.borrow().finished;
            if !already_finished {
                finish(&state, &window_clone, None);
            }
            glib::Propagation::Proceed
        });
    }

    window.present();
    drawing.grab_focus();
}

fn update_selection_ui(
    state: &SelectorState,
    dimensions: &gtk::Label,
    start: &gtk::Button,
    i18n: &I18n,
) {
    if let Some(selection) = state.selection {
        let valid = selection.width >= 16 && selection.height >= 16;
        start.set_sensitive(valid);
        if valid {
            dimensions.set_text(&i18n.tf(
                "area_size",
                &[
                    ("width", selection.width.to_string()),
                    ("height", selection.height.to_string()),
                ],
            ));
        } else {
            dimensions.set_text("");
        }
    } else {
        start.set_sensitive(false);
        dimensions.set_text("");
    }
}

fn current_global_rect(state: &Rc<RefCell<SelectorState>>) -> Option<Rect> {
    let state = state.borrow();
    let selection = state.selection?;
    if selection.width < 16 || selection.height < 16 {
        return None;
    }
    // The overlay is positioned at the monitor origin and shows the frozen
    // screen one-to-one, so widget coordinates are monitor-local coordinates.
    let monitor = state.monitor_geometry;
    Some(Rect {
        x: monitor.x + selection.x,
        y: monitor.y + selection.y,
        width: selection.width,
        height: selection.height,
    })
}

fn finish(state: &Rc<RefCell<SelectorState>>, window: &gtk::Window, rect: Option<Rect>) {
    let callback = {
        let mut state = state.borrow_mut();
        if state.finished {
            return;
        }
        state.finished = true;
        state.on_done.take()
    };
    if let Some(callback) = callback {
        callback(rect);
    }
    window.destroy();
}

fn clamp_normalized_rect(x1: i32, y1: i32, x2: i32, y2: i32, bounds: Rect) -> Rect {
    let left = x1.min(x2).clamp(bounds.x, bounds.x + bounds.width);
    let right = x1.max(x2).clamp(bounds.x, bounds.x + bounds.width);
    let top = y1.min(y2).clamp(bounds.y, bounds.y + bounds.height);
    let bottom = y1.max(y2).clamp(bounds.y, bounds.y + bounds.height);
    Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    if right <= left || bottom <= top {
        return None;
    }
    Some(Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

fn draw_overlay(cr: &cairo::Context, state: &SelectorState, _width: f64, _height: f64) {
    let paint_preview = |cr: &cairo::Context| {
        let Some(preview) = state.preview.as_ref() else {
            return;
        };
        let image_width = preview.width() as f64;
        let image_height = preview.height() as f64;
        if image_width <= 0.0 || image_height <= 0.0 {
            return;
        }
        // `bounds` is the captured stream area in monitor-local coordinates.
        let target_x = state.bounds.x as f64;
        let target_y = state.bounds.y as f64;
        let target_width = state.bounds.width as f64;
        let target_height = state.bounds.height as f64;
        let _ = cr.save();
        let _ = cr.translate(target_x, target_y);
        let _ = cr.scale(target_width / image_width, target_height / image_height);
        let _ = cr.set_source_surface(preview, 0.0, 0.0);
        let _ = cr.paint();
        let _ = cr.restore();
    };

    // A frozen screenshot of the desktop makes the overlay usable on GNOME,
    // where a plain top-level window is not transparent.
    paint_preview(cr);
    let _ = cr.set_source_rgba(0.0, 0.0, 0.0, 0.45);
    let _ = cr.paint();

    if let Some(selection) = state.selection {
        if selection.width >= 1 && selection.height >= 1 {
            if state.preview.is_some() {
                let _ = cr.save();
                cr.rectangle(
                    selection.x as f64,
                    selection.y as f64,
                    selection.width as f64,
                    selection.height as f64,
                );
                cr.clip();
                paint_preview(cr);
                let _ = cr.restore();
            } else {
                cr.set_operator(cairo::Operator::Clear);
                cr.rectangle(
                    selection.x as f64,
                    selection.y as f64,
                    selection.width as f64,
                    selection.height as f64,
                );
                let _ = cr.fill();
                cr.set_operator(cairo::Operator::Over);
            }

            let x = selection.x as f64;
            let y = selection.y as f64;
            let width = selection.width as f64;
            let height = selection.height as f64;

            // A dark halo keeps the frame readable on light content.
            cr.set_line_width(4.0);
            let _ = cr.set_source_rgba(0.0, 0.0, 0.0, 0.45);
            cr.rectangle(x - 1.0, y - 1.0, width + 2.0, height + 2.0);
            let _ = cr.stroke();

            cr.set_line_width(2.0);
            let _ = cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
            cr.rectangle(x, y, width, height);
            let _ = cr.stroke();

            // Corner handles make it obvious that the inner rectangle can be
            // dragged out and which area will be recorded.
            if width >= 24.0 && height >= 24.0 {
                const HANDLE: f64 = 10.0;
                for (corner_x, corner_y) in [
                    (x, y),
                    (x + width - HANDLE, y),
                    (x, y + height - HANDLE),
                    (x + width - HANDLE, y + height - HANDLE),
                ] {
                    cr.rectangle(corner_x, corner_y, HANDLE, HANDLE);
                    let _ = cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
                    let _ = cr.fill_preserve();
                    cr.set_line_width(1.5);
                    let _ = cr.set_source_rgba(0.0, 0.0, 0.0, 0.6);
                    let _ = cr.stroke();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selector(selection: Option<Rect>) -> SelectorState {
        let bounds = Rect {
            x: 0,
            y: 0,
            width: 400,
            height: 300,
        };
        SelectorState {
            monitor_geometry: bounds,
            bounds,
            preview: None,
            selection,
            drag_start: None,
            finished: false,
            on_done: None,
        }
    }

    #[test]
    fn selection_is_framed_and_handled() {
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 400, 300).unwrap();
        {
            let cr = cairo::Context::new(&surface).unwrap();
            draw_overlay(
                &cr,
                &selector(Some(Rect {
                    x: 100,
                    y: 80,
                    width: 200,
                    height: 120,
                })),
                400.0,
                300.0,
            );
        }
        surface.flush();
        let stride = surface.stride() as usize;
        let data = surface.data().unwrap();
        let pixel = |x: usize, y: usize| {
            let index = y * stride + x * 4;
            // Native little-endian ARGB32 is stored as B, G, R, A.
            (
                data[index + 2],
                data[index + 1],
                data[index],
                data[index + 3],
            )
        };

        // The left edge of the selection carries a light frame without the
        // former red accent.
        let (red, green, blue, alpha) = pixel(100, 140);
        assert!(
            red > 200 && green > 200 && blue > 200 && alpha > 200,
            "frame is not light: {red},{green},{blue},{alpha}"
        );

        // The top-left corner handle is filled with the same light colour.
        let (red, green, blue, alpha) = pixel(104, 84);
        assert!(
            red > 200 && green > 200 && blue > 200 && alpha > 200,
            "handle is not light: {red},{green},{blue},{alpha}"
        );

        // The inside is clear because this test has no frozen preview.
        assert_eq!(pixel(200, 140).3, 0);

        // Everything outside is dimmed.
        let outside = pixel(20, 20).3;
        assert!(
            outside > 80 && outside < 170,
            "outside should be dimmed, alpha={outside}"
        );
    }

    #[test]
    fn tiny_selection_has_no_handles() {
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 400, 300).unwrap();
        {
            let cr = cairo::Context::new(&surface).unwrap();
            draw_overlay(
                &cr,
                &selector(Some(Rect {
                    x: 100,
                    y: 80,
                    width: 12,
                    height: 12,
                })),
                400.0,
                300.0,
            );
        }
        surface.flush();
        let stride = surface.stride() as usize;
        let data = surface.data().unwrap();
        let index = 104 * stride + 104 * 4;
        // A tiny selection only has the frame, not a solid handle block.
        assert_ne!(data[index + 3], 0);
    }
}
