use std::fs;
use std::os::fd::AsRawFd;
use std::path::PathBuf;

use gst::prelude::*;

use crate::events::{AppEvent, CaptureInfo, EventSender};
use crate::settings::{AudioSource, VideoQuality};
use crate::utils::Crop;

pub struct Recorder {
    pipeline: gst::Pipeline,
    mux: gst::Element,
    _bus_guard: gst::bus::BusWatchGuard,
    part_path: PathBuf,
    final_path: PathBuf,
}

pub struct RecorderConfig<'a> {
    pub capture: &'a CaptureInfo,
    pub audio_source: AudioSource,
    pub quality: VideoQuality,
    pub crop: Crop,
    pub stream_size: (u32, u32),
    pub final_path: PathBuf,
}

impl Recorder {
    /// Starts recording. The second return value describes an audio source
    /// that was requested but could not be opened; in that case the pipeline
    /// runs without audio instead of failing the whole recording.
    pub fn start(
        config: RecorderConfig<'_>,
        event_tx: EventSender,
    ) -> Result<(Self, Option<String>), String> {
        let part_path = config.final_path.with_extension("mp4.part");
        if let Some(parent) = part_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create recordings folder: {error}"))?;
        }

        let (pipeline, audio_warning) = build_pipeline(&config)?;
        let mux = pipeline
            .by_name("mux")
            .ok_or_else(|| "GStreamer pipeline has no muxer".to_string())?;
        let bus = pipeline
            .bus()
            .ok_or_else(|| "GStreamer pipeline has no bus".to_string())?;

        let playing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let bus_guard = bus
            .add_watch_local(move |_, message| {
                use gst::MessageView;
                match message.view() {
                    MessageView::Eos(..) => {
                        let _ = event_tx.send(AppEvent::PipelineEos);
                    }
                    MessageView::Error(error) => {
                        let text = format!(
                            "{} ({})",
                            error.error(),
                            error.debug().unwrap_or_else(|| "no debug info".into())
                        );
                        eprintln!("record-screen: pipeline error: {text}");
                        let _ = event_tx.send(AppEvent::PipelineError(text));
                    }
                    MessageView::StateChanged(state) => {
                        if state.current() == gst::State::Playing
                            && !playing.swap(true, std::sync::atomic::Ordering::SeqCst)
                        {
                            let _ = event_tx.send(AppEvent::PipelinePlaying);
                        }
                    }
                    MessageView::Warning(warning) => {
                        eprintln!(
                            "record-screen: pipeline warning: {} — {}",
                            warning.error(),
                            warning.debug().unwrap_or_default()
                        );
                    }
                    _ => {}
                }
                glib::ControlFlow::Continue
            })
            .map_err(|error| format!("cannot watch GStreamer bus: {error}"))?;

        // Drive the pipeline from the monotonic system clock. This keeps audio
        // flowing even if the compositor pauses the screen stream while the
        // screen is static, instead of stalling the whole recording.
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));
        pipeline
            .set_state(gst::State::Playing)
            .map_err(|error| format!("cannot start GStreamer pipeline: {error}"))?;

        Ok((
            Self {
                pipeline,
                mux,
                _bus_guard: bus_guard,
                part_path,
                final_path: config.final_path,
            },
            audio_warning,
        ))
    }

    pub fn stop(&self) -> Result<(), String> {
        // The muxer finalises the MP4 when both of its sink pads receive EOS.
        // Sending EOS to the pipeline is not enough for live sources, which
        // never finish on their own.
        let mut sent = false;
        for pad in self.mux.sink_pads().iter() {
            if pad.send_event(gst::event::Eos::new()) {
                sent = true;
            }
        }
        if !sent && !self.pipeline.send_event(gst::event::Eos::new()) {
            return Err("cannot finalize recording: the pipeline is not running".to_string());
        }
        Ok(())
    }

    /// Stop the pipeline and move the temporary `.part` file to its final name.
    /// Returns the final path, or an error together with a partial file if the
    /// muxer had already produced something playable.
    pub fn finish(self) -> (Option<PathBuf>, Option<String>) {
        let _ = self.pipeline.set_state(gst::State::Null);
        drop(self._bus_guard);

        match fs::metadata(&self.part_path) {
            Ok(metadata) if metadata.len() > 0 => {
                match fs::rename(&self.part_path, &self.final_path) {
                    Ok(()) => (Some(self.final_path), None),
                    Err(error) => (
                        Some(self.part_path),
                        Some(format!("cannot move recording to its final name: {error}")),
                    ),
                }
            }
            Ok(_) => {
                let _ = fs::remove_file(&self.part_path);
                (None, Some("recording file is empty".to_string()))
            }
            Err(error) => (None, Some(format!("recording file is missing: {error}"))),
        }
    }
}

fn build_pipeline(config: &RecorderConfig<'_>) -> Result<(gst::Pipeline, Option<String>), String> {
    let width = config.stream_size.0 & !1;
    let height = config.stream_size.1 & !1;
    if width < 2 || height < 2 {
        return Err("screen capture reported an invalid size".to_string());
    }

    let pipeline = gst::Pipeline::new();

    let source = gst::ElementFactory::make("pipewiresrc")
        .property("path", config.capture.node_id.to_string())
        .property("fd", config.capture.fd.as_raw_fd())
        .property("do-timestamp", true)
        .property("keepalive-time", 1000i32)
        .property("resend-last", true)
        .build()
        .map_err(|error| format!("pipewiresrc is unavailable: {error}"))?;

    let video_queue = make("queue")?;
    let convert = make("videoconvert")?;
    let scale = make("videoscale")?;

    let size_caps = gst::Caps::builder("video/x-raw")
        .field("width", width as i32)
        .field("height", height as i32)
        .build();
    let size_filter = gst::ElementFactory::make("capsfilter")
        .property("caps", &size_caps)
        .build()
        .map_err(element_error("capsfilter"))?;

    let crop = gst::ElementFactory::make("videocrop")
        .property("left", config.crop.left)
        .property("right", config.crop.right)
        .property("top", config.crop.top)
        .property("bottom", config.crop.bottom)
        .build()
        .map_err(element_error("videocrop"))?;

    let rate = make("videorate")?;
    let frame_caps = gst::Caps::builder("video/x-raw")
        .field("framerate", gst::Fraction::new(30, 1))
        .field("format", "I420")
        .build();
    let frame_filter = gst::ElementFactory::make("capsfilter")
        .property("caps", &frame_caps)
        .build()
        .map_err(element_error("capsfilter"))?;

    let encoder = gst::ElementFactory::make("x264enc")
        .build()
        .map_err(|error| {
            format!("x264enc is unavailable ({error}). Install gstreamer1.0-plugins-ugly.")
        })?;
    encoder.set_property("bitrate", config.quality.bitrate());
    encoder.set_property("key-int-max", 60u32);
    encoder.set_property("bframes", 0u32);
    encoder.set_property("threads", 0u32);
    encoder.set_property_from_str("speed-preset", "veryfast");
    encoder.set_property_from_str("tune", "zerolatency");

    let h264parse = make("h264parse")?;
    let video_out_queue = make("queue")?;

    let mut audio_warning = None;
    let audio = if config.audio_source == AudioSource::None {
        None
    } else {
        match build_audio_branch(config.audio_source) {
            Ok(branch) => Some(branch),
            Err(error) => {
                eprintln!(
                    "record-screen: cannot open the selected audio source: {error}; \
                     continuing without audio"
                );
                audio_warning = Some(error);
                None
            }
        }
    };

    let mux = make("mp4mux")?;
    mux.set_property("name", "mux");
    mux.set_property("fragment-duration", 500u32);
    mux.set_property_from_str("fragment-mode", "first-moov-then-finalise");

    let filesink = gst::ElementFactory::make("filesink")
        .property("location", config.final_path.with_extension("mp4.part"))
        .build()
        .map_err(element_error("filesink"))?;

    let mut elements: Vec<&gst::Element> = vec![
        &source,
        &video_queue,
        &convert,
        &scale,
        &size_filter,
        &crop,
        &rate,
        &frame_filter,
        &encoder,
        &h264parse,
        &video_out_queue,
        &mux,
        &filesink,
    ];
    if let Some(audio) = &audio {
        elements.extend([
            &audio.source,
            &audio.queue,
            &audio.convert,
            &audio.resample,
            &audio.filter,
            &audio.encoder,
            &audio.parse,
            &audio.out_queue,
        ]);
    }
    pipeline
        .add_many(&elements)
        .map_err(|error| format!("cannot assemble pipeline: {error}"))?;

    gst::Element::link_many([
        &source,
        &video_queue,
        &convert,
        &scale,
        &size_filter,
        &crop,
        &rate,
        &frame_filter,
        &encoder,
        &h264parse,
        &video_out_queue,
    ])
    .map_err(|error| format!("cannot link video pipeline: {error}"))?;

    if let Some(audio) = &audio {
        gst::Element::link_many([
            &audio.source,
            &audio.queue,
            &audio.convert,
            &audio.resample,
            &audio.filter,
            &audio.encoder,
            &audio.parse,
            &audio.out_queue,
        ])
        .map_err(|error| format!("cannot link audio pipeline: {error}"))?;
    }

    gst::Element::link_many([&mux, &filesink])
        .map_err(|error| format!("cannot link MP4 writer: {error}"))?;

    let video_pad = mux
        .request_pad_simple("video_0")
        .ok_or_else(|| "MP4 muxer rejected the video pad".to_string())?;
    let video_src = video_out_queue
        .static_pad("src")
        .ok_or_else(|| "video queue has no source pad".to_string())?;
    if let Err(error) = video_src.link(&video_pad) {
        return Err(format!("cannot link video encoder to MP4 muxer: {error:?}"));
    }

    if let Some(audio) = &audio {
        let audio_pad = mux
            .request_pad_simple("audio_0")
            .ok_or_else(|| "MP4 muxer rejected the audio pad".to_string())?;
        let audio_src = audio
            .out_queue
            .static_pad("src")
            .ok_or_else(|| "audio queue has no source pad".to_string())?;
        if let Err(error) = audio_src.link(&audio_pad) {
            return Err(format!("cannot link audio encoder to MP4 muxer: {error:?}"));
        }
    }

    Ok((pipeline, audio_warning))
}

struct AudioBranch {
    source: gst::Element,
    queue: gst::Element,
    convert: gst::Element,
    resample: gst::Element,
    filter: gst::Element,
    encoder: gst::Element,
    parse: gst::Element,
    out_queue: gst::Element,
}

/// Some distributions (for example Fedora) do not build `voaacenc`. Prefer it
/// where it exists and fall back to the encoders that are available there.
const AAC_ENCODERS: &[&str] = &["voaacenc", "fdkaacenc", "avenc_aac"];

/// Returns the first available AAC encoder factory name.
pub fn aac_encoder_name() -> Option<&'static str> {
    AAC_ENCODERS
        .iter()
        .copied()
        .find(|name| gst::ElementFactory::find(name).is_some())
}

fn build_audio_branch(audio_source: AudioSource) -> Result<AudioBranch, String> {
    let source = audio_source_element(audio_source)?;
    if source.find_property("client-name").is_some() {
        source.set_property("client-name", "Record Screen");
    }

    let queue = make("queue")?;
    let convert = make("audioconvert")?;
    let resample = make("audioresample")?;
    let caps = gst::Caps::builder("audio/x-raw")
        .field("format", "S16LE")
        .field("rate", 48_000i32)
        .field("channels", 2i32)
        .build();
    let filter = gst::ElementFactory::make("capsfilter")
        .property("caps", &caps)
        .build()
        .map_err(element_error("capsfilter"))?;
    let encoder_name = aac_encoder_name().ok_or_else(|| {
        "no AAC encoder is available (tried voaacenc, fdkaacenc and avenc_aac)".to_string()
    })?;
    let encoder = make(encoder_name)?;
    encoder.set_property("bitrate", 160_000i32);
    let parse = make("aacparse")?;
    let out_queue = make("queue")?;

    Ok(AudioBranch {
        source,
        queue,
        convert,
        resample,
        filter,
        encoder,
        parse,
        out_queue,
    })
}

/// Builds a PulseAudio source, preferring a device from the GStreamer device
/// list so that microphone and monitor sources are not mixed up.
///
/// PipeWire can expose the same hardware through both its PipeWire and
/// PulseAudio device providers; in that case there is no `pulsesrc` entry in
/// the list and we fall back to PulseAudio's default source. For system audio
/// that is the monitor of the default sink.
fn audio_source_element(audio_source: AudioSource) -> Result<gst::Element, String> {
    let monitor = gst::DeviceMonitor::new();
    if monitor.add_filter(Some("Audio/Source"), None).is_none() {
        return fallback_audio_source(audio_source);
    }
    if let Err(error) = monitor.start() {
        eprintln!("record-screen: cannot enumerate audio devices: {error}");
        return fallback_audio_source(audio_source);
    }

    let devices = monitor.devices();
    monitor.stop();

    let want_monitor = audio_source == AudioSource::System;
    let mut fallback = None;
    for device in devices {
        let Ok(element) = device.create_element(None) else {
            continue;
        };
        let is_pulse = element
            .factory()
            .map(|factory| factory.name().as_str() == "pulsesrc")
            .unwrap_or(false);
        if !is_pulse {
            continue;
        }

        let properties = device.properties();
        let device_class = properties
            .as_ref()
            .and_then(|properties| properties.get::<String>("device.class").ok());
        let is_monitor = device_class.as_deref() == Some("monitor")
            || device.display_name().starts_with("Monitor of");
        if is_monitor != want_monitor {
            continue;
        }

        let is_default = properties
            .as_ref()
            .and_then(|properties| properties.get::<bool>("is-default").ok())
            .unwrap_or(false);
        if is_default {
            return Ok(element);
        }
        if fallback.is_none() {
            fallback = Some(element);
        }
    }

    if let Some(element) = fallback {
        return Ok(element);
    }

    fallback_audio_source(audio_source)
}

/// Uses PulseAudio's default devices. This is also the path taken when the
/// device monitor lists the hardware only through PipeWire.
fn fallback_audio_source(audio_source: AudioSource) -> Result<gst::Element, String> {
    let source = make("pulsesrc")?;
    if audio_source == AudioSource::System {
        source.set_property("device", "@DEFAULT_MONITOR@");
    }
    Ok(source)
}

fn make(name: &str) -> Result<gst::Element, String> {
    gst::ElementFactory::make(name)
        .build()
        .map_err(element_error(name))
}

fn element_error(name: &str) -> impl FnOnce(glib::BoolError) -> String + '_ {
    move |error| format!("GStreamer element {name} is unavailable: {error}")
}
