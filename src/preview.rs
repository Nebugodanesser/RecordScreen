//! Grabs a single frame from the portal's PipeWire stream.
//!
//! The area selection overlay is a normal top-level window on compositors
//! without `wlr-layer-shell` (GNOME). Such a window is not transparent there,
//! so instead of relying on the desktop shining through, we use a frozen
//! screenshot of the screen as the overlay background. The user sees exactly
//! what was on screen and can drag out the area.

use std::os::fd::AsRawFd;

use gst::prelude::*;

use crate::events::CaptureInfo;

/// Returns the monitor image as a Cairo surface, or `None` if the frame could
/// not be grabbed (the caller then falls back to a plain window).
pub fn grab(capture: &CaptureInfo) -> Option<gtk::cairo::ImageSurface> {
    // A second PipeWire consumer of the same node is allowed. Work on a
    // duplicate of the portal fd so the recorder's descriptor stays valid.
    let fd = capture.fd.try_clone().ok()?;
    let path = std::env::temp_dir().join(format!(
        "record-screen-preview-{}.png",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);

    let pipeline = gst::Pipeline::new();
    let shot = build_and_run(&pipeline, capture.node_id, fd.as_raw_fd(), &path);
    let _ = pipeline.set_state(gst::State::Null);

    if let Err(error) = &shot {
        eprintln!("record-screen: cannot grab area preview: {error}");
        let _ = std::fs::remove_file(&path);
        return None;
    }

    let mut file = std::fs::File::open(&path).ok()?;
    let surface = gtk::cairo::ImageSurface::create_from_png(&mut file).ok();
    let _ = std::fs::remove_file(&path);
    surface
}

fn build_and_run(
    pipeline: &gst::Pipeline,
    node_id: u32,
    fd: i32,
    path: &std::path::Path,
) -> Result<(), String> {
    let make = |name: &str| {
        gst::ElementFactory::make(name)
            .build()
            .map_err(|error| format!("cannot create {name}: {error}"))
    };

    let source = gst::ElementFactory::make("pipewiresrc")
        .property("path", node_id.to_string())
        .property("fd", fd)
        .property("do-timestamp", true)
        .property("num-buffers", 1i32)
        .build()
        .map_err(|error| format!("cannot create pipewiresrc: {error}"))?;
    let convert = make("videoconvert")?;
    let encoder = make("pngenc")?;
    let sink = gst::ElementFactory::make("filesink")
        .property("location", path.to_string_lossy().as_ref())
        .build()
        .map_err(|error| format!("cannot create filesink: {error}"))?;

    pipeline
        .add_many([&source, &convert, &encoder, &sink])
        .map_err(|error| format!("cannot assemble preview pipeline: {error}"))?;
    gst::Element::link_many([&source, &convert, &encoder, &sink])
        .map_err(|error| format!("cannot link preview pipeline: {error}"))?;

    pipeline
        .set_state(gst::State::Playing)
        .map_err(|error| format!("cannot start preview pipeline: {error}"))?;

    let bus = pipeline.bus().ok_or_else(|| "no bus".to_string())?;
    let message = bus.timed_pop_filtered(
        gst::ClockTime::from_seconds(3),
        &[gst::MessageType::Eos, gst::MessageType::Error],
    );
    match message {
        Some(message) => match message.view() {
            gst::MessageView::Eos(..) => Ok(()),
            gst::MessageView::Error(error) => Err(error.error().to_string()),
            _ => Err("unexpected bus message".to_string()),
        },
        None => Err("timed out waiting for a screen frame".to_string()),
    }
}
