//! Headless self test for the GStreamer half of the recorder. It uses the same
//! encoders and muxer as a real recording but generates test media instead of
//! asking the desktop portal for a monitor stream. Run it with `--self-test`.

use std::path::PathBuf;
use std::time::Duration;

use gst::prelude::*;

const REQUIRED_ELEMENTS: &[&str] = &[
    "pipewiresrc",
    "pulsesrc",
    "videoconvert",
    "videoscale",
    "videocrop",
    "videorate",
    "x264enc",
    "h264parse",
    "aacparse",
    "mp4mux",
    "filesink",
    "pngenc",
];

pub fn run() -> Result<PathBuf, String> {
    let mut missing = Vec::new();
    for name in REQUIRED_ELEMENTS {
        if gst::ElementFactory::find(name).is_none() {
            missing.push(*name);
        }
    }
    let aac_encoder = crate::recorder::aac_encoder_name();
    if aac_encoder.is_none() {
        missing.push("AAC encoder (voaacenc, fdkaacenc or avenc_aac)");
    }
    if !missing.is_empty() {
        return Err(format!(
            "missing GStreamer elements: {}. Install gstreamer1.0-plugins-good, \
             gstreamer1.0-plugins-bad, gstreamer1.0-plugins-ugly and gstreamer1.0-pipewire.",
            missing.join(", ")
        ));
    }
    let aac_encoder = aac_encoder.expect("checked above");

    let path = std::env::temp_dir().join("record-screen-self-test.mp4");
    let _ = std::fs::remove_file(&path);

    let pipeline = gst::Pipeline::new();
    let make = |name: &str| {
        gst::ElementFactory::make(name)
            .build()
            .map_err(|error| format!("cannot create {name}: {error}"))
    };

    let video_src = make("videotestsrc")?;
    // 30 seconds at 30 fps, matching the 30 seconds of test audio so that
    // both streams end together and the muxer keeps both tracks.
    video_src.set_property("num-buffers", 900i32);

    let video_caps = gst::Caps::builder("video/x-raw")
        .field("width", 640i32)
        .field("height", 360i32)
        .field("framerate", gst::Fraction::new(30, 1))
        .build();
    let video_filter = make("capsfilter")?;
    video_filter.set_property("caps", &video_caps);

    let video_convert = make("videoconvert")?;
    let video_encoder = make("x264enc")?;
    video_encoder.set_property_from_str("speed-preset", "veryfast");
    video_encoder.set_property_from_str("tune", "zerolatency");
    video_encoder.set_property("bitrate", 2000u32);
    let video_parse = make("h264parse")?;

    let audio_src = make("audiotestsrc")?;
    audio_src.set_property("num-buffers", 30i32);
    audio_src.set_property("samplesperbuffer", 48_000i32);
    audio_src.set_property("volume", 0.05f64);
    let audio_convert = make("audioconvert")?;
    let audio_resample = make("audioresample")?;
    let audio_caps = gst::Caps::builder("audio/x-raw")
        .field("format", "S16LE")
        .field("rate", 48_000i32)
        .field("channels", 2i32)
        .build();
    let audio_filter = make("capsfilter")?;
    audio_filter.set_property("caps", &audio_caps);
    let audio_encoder = make(aac_encoder)?;
    let audio_parse = make("aacparse")?;

    let mux = make("mp4mux")?;
    mux.set_property("fragment-duration", 500u32);
    mux.set_property_from_str("fragment-mode", "first-moov-then-finalise");
    let sink = make("filesink")?;
    sink.set_property("location", path.to_string_lossy().as_ref());

    pipeline
        .add_many([
            &video_src,
            &video_filter,
            &video_convert,
            &video_encoder,
            &video_parse,
            &audio_src,
            &audio_convert,
            &audio_resample,
            &audio_filter,
            &audio_encoder,
            &audio_parse,
            &mux,
            &sink,
        ])
        .map_err(|error| format!("cannot assemble pipeline: {error}"))?;

    gst::Element::link_many([
        &video_src,
        &video_filter,
        &video_convert,
        &video_encoder,
        &video_parse,
    ])
    .map_err(|error| format!("cannot link video branch: {error}"))?;
    gst::Element::link_many([
        &audio_src,
        &audio_convert,
        &audio_resample,
        &audio_filter,
        &audio_encoder,
        &audio_parse,
    ])
    .map_err(|error| format!("cannot link audio branch: {error}"))?;
    gst::Element::link_many([&mux, &sink])
        .map_err(|error| format!("cannot link muxer: {error}"))?;

    let video_pad = mux
        .request_pad_simple("video_0")
        .ok_or_else(|| "mp4mux rejected video_0".to_string())?;
    let video_out = video_parse
        .static_pad("src")
        .ok_or_else(|| "h264parse has no src pad".to_string())?;
    if video_out.link(&video_pad).is_err() {
        return Err("cannot link video branch to mp4mux".to_string());
    }

    let audio_pad = mux
        .request_pad_simple("audio_0")
        .ok_or_else(|| "mp4mux rejected audio_0".to_string())?;
    let audio_out = audio_parse
        .static_pad("src")
        .ok_or_else(|| "aacparse has no src pad".to_string())?;
    if audio_out.link(&audio_pad).is_err() {
        return Err("cannot link audio branch to mp4mux".to_string());
    }

    pipeline
        .set_state(gst::State::Playing)
        .map_err(|error| format!("cannot start pipeline: {error}"))?;

    let bus = pipeline.bus().ok_or_else(|| "no bus".to_string())?;
    let message = bus.timed_pop_filtered(
        gst::ClockTime::from_seconds(30),
        &[gst::MessageType::Eos, gst::MessageType::Error],
    );
    let _ = pipeline.set_state(gst::State::Null);

    match message {
        Some(message) => match message.view() {
            gst::MessageView::Eos(..) => {}
            gst::MessageView::Error(error) => {
                return Err(format!("pipeline error: {}", error.error()));
            }
            _ => return Err("unexpected bus message".to_string()),
        },
        None => return Err("pipeline timed out".to_string()),
    }

    let size = std::fs::metadata(&path)
        .map_err(|error| format!("output file is missing: {error}"))?
        .len();
    if size < 1024 {
        return Err(format!("output file is too small ({size} bytes)"));
    }

    std::thread::sleep(Duration::from_millis(10));
    Ok(path)
}
