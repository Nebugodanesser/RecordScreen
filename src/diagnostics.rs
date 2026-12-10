use std::path::Path;

use glib::variant::ToVariant;

use crate::i18n::I18n;
use crate::paths;
use crate::settings::Settings;

const VIDEO_ELEMENTS: &[&str] = &[
    "pipewiresrc",
    "videoconvert",
    "videoscale",
    "videocrop",
    "videorate",
    "x264enc",
    "h264parse",
    "mp4mux",
    "filesink",
];

const PREVIEW_ELEMENTS: &[&str] = &["pngenc"];

const AUDIO_ELEMENTS: &[&str] = &["pulsesrc", "aacparse"];

pub fn run_check() -> bool {
    let mut problems = 0u32;

    println!("Record Screen {}", env!("CARGO_PKG_VERSION"));
    println!();

    println!("System");
    println!("  OS: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".into());
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".into());
    println!("  Session: {session} ({desktop})");
    if let Ok(display) = std::env::var("WAYLAND_DISPLAY") {
        println!("  Wayland display: {display}");
    }

    let bus = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>);
    let connection = match &bus {
        Ok(connection) => {
            println!("  Session bus: available");
            Some(connection.clone())
        }
        Err(error) => {
            println!("  Session bus: unavailable ({error})");
            problems += 1;
            None
        }
    };

    if let Some(connection) = &connection {
        match name_has_owner(connection, "org.freedesktop.portal.Desktop") {
            Ok(true) => println!("  Desktop portal: available"),
            Ok(false) => {
                println!("  Desktop portal: not running");
                problems += 1;
            }
            Err(error) => {
                println!("  Desktop portal: cannot query ({error})");
                problems += 1;
            }
        }
    }

    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from);
    check_socket(
        "  PipeWire socket",
        runtime_dir.as_deref().map(|dir| dir.join("pipewire-0")),
        &mut problems,
    );
    check_socket(
        "  PulseAudio socket",
        runtime_dir
            .as_deref()
            .map(|dir| dir.join("pulse").join("native")),
        &mut problems,
    );

    if let Some(connection) = &connection {
        let watcher = name_has_owner(connection, "org.kde.StatusNotifierWatcher").unwrap_or(false)
            || name_has_owner(connection, "org.ayatana.indicator.application").unwrap_or(false);
        println!(
            "  Tray watcher: {} (optional)",
            if watcher { "available" } else { "not found" }
        );
    }

    println!();
    println!("Libraries");
    println!(
        "  GTK: {}.{}.{}",
        gtk::major_version(),
        gtk::minor_version(),
        gtk::micro_version()
    );
    // libadwaita's version helpers require GTK to be initialised, which in
    // turn needs a display. Keep `--check` usable over SSH by skipping that
    // line when no display is available.
    if gtk::init().is_ok() {
        let _ = adw::init();
        println!(
            "  libadwaita: {}.{}.{}",
            adw::major_version(),
            adw::minor_version(),
            adw::micro_version()
        );
    } else {
        println!("  libadwaita: not checked (no display)");
    }
    if let Err(error) = gst::init() {
        println!("  GStreamer: cannot initialise ({error})");
        problems += 1;
    } else {
        println!("  GStreamer: {}", gst::version_string());
    }

    println!();
    println!("GStreamer elements");
    problems += check_elements("video", VIDEO_ELEMENTS);
    problems += check_elements("preview", PREVIEW_ELEMENTS);
    problems += check_elements("audio", AUDIO_ELEMENTS);
    match crate::recorder::aac_encoder_name() {
        Some(name) => println!("  {name}: OK (audio encoder)"),
        None => {
            println!("  AAC encoder: MISSING (audio)");
            problems += 1;
        }
    }

    let settings = Settings::load();
    let lang = I18n::load(settings.language).lang();
    println!();
    println!("Paths");
    println!("  Settings: {}", paths::settings_path().display());
    println!("  Videos: {}", paths::videos_dir().display());
    println!("  Recordings: {}", paths::recordings_dir(lang).display());

    println!();
    if problems == 0 {
        println!("Result: OK");
        true
    } else {
        println!("Result: {problems} problem(s) found");
        false
    }
}

fn check_elements(group: &str, elements: &[&str]) -> u32 {
    let mut missing = 0;
    for name in elements {
        if gst::ElementFactory::find(name).is_some() {
            println!("  {name}: OK");
        } else {
            println!("  {name}: MISSING ({group})");
            missing += 1;
        }
    }
    missing
}

fn check_socket(label: &str, path: Option<std::path::PathBuf>, problems: &mut u32) {
    match path {
        Some(path) if Path::new(&path).exists() => println!("{label}: present"),
        Some(path) => {
            println!("{label}: missing ({})", path.display());
            *problems += 1;
        }
        None => {
            println!("{label}: unknown (XDG_RUNTIME_DIR is not set)");
            *problems += 1;
        }
    }
}

fn name_has_owner(connection: &gio::DBusConnection, name: &str) -> Result<bool, String> {
    let reply = connection
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            Some(&(name,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            3_000,
            None::<&gio::Cancellable>,
        )
        .map_err(|error| error.to_string())?;
    reply
        .get::<(bool,)>()
        .map(|(owned,)| owned)
        .ok_or_else(|| "unexpected D-Bus reply".to_string())
}
