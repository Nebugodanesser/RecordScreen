mod cli;
mod diagnostics;
mod events;
mod i18n;
mod indicator;
mod layer_shell;
mod logging;
mod paths;
mod placement;
mod portal;
mod preview;
mod recorder;
mod region;
mod self_test;
mod settings;
mod tray;
mod utils;
mod window;

use clap::Parser;
use gtk::prelude::*;

use crate::window::APP_ID;

const ICON_RESOURCE_PATH: &str = "/io/github/recordscreen/RecordScreen/icons";
const CSS_RESOURCE_PATH: &str = "/io/github/recordscreen/RecordScreen/css/style.css";

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let cli = match cli::Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(error) => {
            let code = error.exit_code();
            let _ = error.print();
            return glib::ExitCode::new(code as u8);
        }
    };

    logging::set_verbose(cli.verbose);
    logging::log(format!("arguments: {args:?}"));

    if let Err(error) = cli.validate() {
        eprintln!("record-screen: {error}");
        return glib::ExitCode::FAILURE;
    }

    if cli.self_test {
        return run_self_test();
    }
    if cli.check {
        return if diagnostics::run_check() {
            glib::ExitCode::SUCCESS
        } else {
            glib::ExitCode::FAILURE
        };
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
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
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

    app.connect_command_line(|app, command_line| {
        let remote_args: Vec<String> = command_line
            .arguments()
            .into_iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();

        let cli = match cli::Cli::try_parse_from(&remote_args) {
            Ok(cli) => cli,
            Err(error) => {
                eprintln!("{error}");
                command_line.set_exit_code(glib::ExitCode::new(2));
                return glib::ExitCode::new(2);
            }
        };

        logging::set_verbose(cli.verbose);
        if let Err(error) = cli.validate() {
            eprintln!("record-screen: {error}");
            command_line.set_exit_code(glib::ExitCode::new(2));
            return glib::ExitCode::new(2);
        }

        let status = window::dispatch_command_line(app, command_line, cli);
        command_line.set_exit_code(status);
        status
    });

    app.connect_activate(|app| {
        window::show_main_window(app);
    });

    app.run_with_args(&args)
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
