mod events;
mod i18n;
mod indicator;
mod layer_shell;
mod paths;
mod portal;
mod preview;
mod recorder;
mod region;
mod self_test;
mod settings;
mod tray;
mod utils;
mod window;

use gtk::prelude::*;

use crate::window::APP_ID;

const ICON_RESOURCE_PATH: &str = "/io/github/recordscreen/RecordScreen/icons";
const CSS_RESOURCE_PATH: &str = "/io/github/recordscreen/RecordScreen/css/style.css";

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--self-test") {
        return run_self_test();
    }
    // Unattended test helper: start recording immediately and stop after the
    // given number of seconds. Handy for CI and for checking that the file
    // duration matches the wall-clock time.
    let mut app_args: Vec<String> = Vec::new();
    if let Some(index) = args.iter().position(|arg| arg == "--record-seconds") {
        if let Some(seconds) = args.get(index + 1).and_then(|value| value.parse::<u64>().ok()) {
            window::set_auto_record_seconds(seconds);
        }
        for (position, arg) in args.iter().enumerate() {
            if position != index && position != index + 1 {
                app_args.push(arg.clone());
            }
        }
    } else {
        app_args = args.iter().map(Into::into).collect();
    }

    if let Err(error) = gst::init() {
        eprintln!("record-screen: cannot initialise GStreamer: {error}");
    }
    if let Err(error) = adw::init() {
        eprintln!("record-screen: cannot initialise libadwaita: {error}");
        return glib::ExitCode::FAILURE;
    }
    if let Err(error) = gio::resources_register_include!("record-screen.gresource") {
        eprintln!("record-screen: cannot register resources: {error}");
        return glib::ExitCode::FAILURE;
    }

    glib::set_application_name("Record Screen");
    glib::set_prgname(Some("record-screen"));
    gtk::Window::set_default_icon_name(APP_ID);

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .build();

    app.connect_startup(|_| {
        let Some(display) = gtk::gdk::Display::default() else {
            eprintln!("record-screen: no display available");
            return;
        };

        let icon_theme = gtk::IconTheme::for_display(&display);
        icon_theme.add_resource_path(ICON_RESOURCE_PATH);

        let provider = gtk::CssProvider::new();
        provider.load_from_resource(CSS_RESOURCE_PATH);
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });

    app.connect_activate(|app| {
        window::show_main_window(app);
    });

    app.run_with_args(&app_args)
}

fn run_self_test() -> glib::ExitCode {
    if let Err(error) = gst::init() {
        eprintln!("self-test: cannot initialise GStreamer: {error}");
        return glib::ExitCode::FAILURE;
    }
    match self_test::run() {
        Ok(path) => {
            println!("self-test: OK — wrote {}", path.display());
            glib::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("self-test: FAILED — {error}");
            glib::ExitCode::FAILURE
        }
    }
}
