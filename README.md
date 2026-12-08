# Record Screen

A small screen recorder for GNOME, written in Rust with GTK4 and libadwaita.
Record the whole screen or a selected area, with microphone or system audio, and
save the result as an MP4 file.

<p align="center">
  <img src="screenshots/dark.png" width="45%" alt="Record Screen in the dark theme">
  <img src="screenshots/light.png" width="45%" alt="Record Screen in the light theme">
</p>

## Features

- Full screen or rectangular area capture.
- Microphone, system audio (PipeWire/PulseAudio monitor source) or no audio.
- MP4 output: H.264 + AAC, 30 fps. Quality presets: high (12 Mbps), standard
  (8 Mbps) and economy (4 Mbps).
- Compact main window with a separate **Settings** window for the save folder,
  appearance and language.
- Recording timer and stop button. GNOME shows its own screencast indicator; on
  compositors with `wlr-layer-shell` the app also shows a floating timer pill.
- Tray icon with the elapsed time and a stop command. Closing the main window
  hides the app to the tray; quit from the tray menu.
- Light, dark and system themes.
- Six interface languages: English, Russian, Simplified Chinese, Spanish, French
  and German. Translations can be edited without rebuilding the app.
- Settings are stored in `~/.config/record-screen/settings.toml`.
- Full command-line interface for scripting, including start, stop, toggle and a
  dependency check.

## Screenshots

<p align="center">
  <img src="screenshots/settings.png" width="60%" alt="Settings window">
</p>

## Requirements

- Linux with GNOME Shell and Wayland (X11 is not supported by the area overlay).
- Supported distributions: Debian 12, Debian 13, Ubuntu 22.04, Ubuntu 24.04
  and Ubuntu 26.04.
- GTK 4.6+ and libadwaita 1.1+ (the versions shipped by the distributions
  above).
- GStreamer 1.20+ with `pipewiresrc`, `pulsesrc`, `x264enc`, `voaacenc` and
  `mp4mux`.
- `xdg-desktop-portal` and `xdg-desktop-portal-gnome`.
- PipeWire and the PulseAudio-compatible layer (`pipewire-pulse`).
- `libgtk4-layer-shell` — optional and loaded at runtime. It provides the
  floating timer and the area overlay on compositors that support
  `wlr-layer-shell` (KDE Plasma, Sway). It is not required to build or run the
  application. GNOME does not support that protocol; there the app uses native
  windows, the GNOME screencast indicator and a frozen screenshot for area
  selection.
- On GNOME, an AppIndicator/StatusNotifier host extension is needed for the tray
  icon. The Debian/Ubuntu package `gnome-shell-extension-appindicator` provides
  the `ubuntu-appindicators@ubuntu.com` extension; an upstream installation uses
  `appindicatorsupport@rgcjonas.gmail.com`. The package does not enable the
  extension automatically — see
  [Tray icon on GNOME](#tray-icon-on-gnome-appindicator). Without it the app still
  works, but the tray icon is missing and the timer is only visible in the GNOME
  screencast indicator.

## Installation

### Debian/Ubuntu package

Release builds are distributed as a `.deb` package with the runtime dependencies
declared, including the GStreamer plugins and the desktop portal. When a package
is available on the GitHub Releases page, install it with:

```bash
sudo apt install ./record-screen_*.deb
```

### From source

Install the build and runtime dependencies:

```bash
sudo apt update
sudo apt install \
  build-essential pkg-config \
  libgtk-4-dev libadwaita-1-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
  gstreamer1.0-pipewire gstreamer1.0-plugins-base \
  gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
  gstreamer1.0-plugins-ugly gstreamer1.0-tools \
  xdg-desktop-portal xdg-desktop-portal-gnome \
  gnome-shell-extension-appindicator
```

The optional `libgtk4-layer-shell0` runtime package is not needed on GNOME. If
your distribution provides it, the app loads it automatically at startup for the
floating timer and area overlay on `wlr-layer-shell` compositors.

Install Rust 1.85 or newer if it is not available yet:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

Build and install:

```bash
make build
sudo make install
```

`make install` only copies the already built files; run `make build` as your
normal user first so that Rust is not invoked through `sudo`.

After the first install, log out and back in. GNOME Shell needs to discover the
new `.desktop` file before it accepts notifications from the application. The
tray icon also needs the AppIndicator extension, which is not enabled by
default — see [Tray icon on GNOME](#tray-icon-on-gnome-appindicator).

The default prefix is `/usr/local`. To install under `/usr`:

```bash
sudo make install PREFIX=/usr
```

Uninstall:

```bash
sudo make uninstall
```

After installation, start **Record Screen** from the application menu.

### Tray icon on GNOME (AppIndicator)

GNOME Shell does not display StatusNotifier/AppIndicator icons by default. The
`gnome-shell-extension-appindicator` package only installs the extension; on a
clean system it is disabled, so the tray icon does not appear until the extension
is enabled.

Install the package and find the extension ID it provides:

```bash
sudo apt install gnome-shell-extension-appindicator
gnome-extensions list | grep -i appindicator
```

On Debian 12 and Ubuntu this is usually `ubuntu-appindicators@ubuntu.com`; some
packages use the upstream ID `appindicatorsupport@rgcjonas.gmail.com`. Enable the
ID shown by the command:

```bash
gnome-extensions enable ubuntu-appindicators@ubuntu.com

# If the list showed the upstream ID instead:
# gnome-extensions enable appindicatorsupport@rgcjonas.gmail.com
```

Check that it is active:

```bash
gnome-extensions info ubuntu-appindicators@ubuntu.com
```

The `State` line should be `ENABLED`. On Wayland, if the icon still does not
appear, log out and back in once, then start Record Screen again. Without the
extension the application still works, but the tray icon and its stop menu are
unavailable and the timer is only visible in the GNOME screencast indicator.

## Usage

1. Choose the capture mode: **Full screen** or **Selected area**.
2. Choose the audio source (**Microphone**, **System output** or **No audio**)
   and the video quality.
3. Open **Settings** from the main menu to change the save folder, theme or
   language. The folder button opens a native folder chooser.
4. Press the red **Start recording** button, or `Ctrl+R`.
5. Select the screen in the GNOME dialog and confirm access.
   - For **Selected area**, GNOME first asks which screen to record, then shows a
     frozen screenshot of the desktop. Drag a rectangle, then press **Record** or
     `Enter`. `Esc` cancels. The frozen preview is intentional: it lets you see
     the screen content while selecting the area.
6. While recording, the main window is hidden. Stop the recording from the GNOME
   screencast indicator, the tray menu, or the floating pill (on supported
   compositors).
7. The file is saved automatically. The GNOME notification shows the file name;
   clicking it opens the file manager with the recording selected.

If recording stops with an error, the already captured part is kept as a partial
MP4 file.

## Command line

The same binary can be driven from a terminal, a script or a keyboard shortcut.
The first invocation starts the application; later invocations talk to the
running instance, so `--stop` and `--toggle` work even when the window is hidden
in the tray.

```bash
record-screen                 # show the main window
record-screen --start         # start recording
record-screen --stop          # stop the current recording
record-screen --toggle        # start when idle, stop when recording
```

Options that affect a recording can be combined with `--start` or `--toggle`:

| Option | Description |
| --- | --- |
| `-d`, `--duration SECONDS` | Stop automatically after the given time |
| `-m`, `--mode MODE` | `fullscreen` or `area` |
| `-a`, `--audio SOURCE` | `microphone`, `system` or `none` |
| `-q`, `--quality QUALITY` | `high`, `standard` or `economy` |
| `-o`, `--output DIR` | Save the recording in `DIR` |
| `--language CODE` | `system`, `en`, `ru`, `zh_CN`, `es_ES`, `fr_FR` or `de_DE` |
| `--hidden` | Do not show the main window; stay in the tray |
| `-v`, `--verbose` | Print diagnostics to stderr |

These options apply to the current invocation only. They do not change
`settings.toml`, and changing the same setting in the GUI clears the override.

Examples:

```bash
record-screen --start --mode area --duration 60
record-screen --start --audio none --quality high -o ~/Videos/Demos
record-screen --toggle --language en
record-screen --check
```

`--check` prints the GTK, libadwaita and GStreamer versions, the available
GStreamer elements, the desktop portal, the PipeWire/PulseAudio sockets and the
configuration paths, then exits. It is safe to run over SSH without a display.
The exit status is `0` when everything required is present.

Run `record-screen --help` for the complete list.

## Save location

Recordings are stored in the XDG videos directory (usually `~/Videos`) in a
subfolder named after the interface language:

| Language | Folder |
| --- | --- |
| English | `Screen Records` |
| Russian | `Записи экрана` |
| Simplified Chinese | `屏幕录像` |
| Spanish | `Grabaciones de pantalla` |
| French | `Enregistrements d'écran` |
| German | `Bildschirmaufnahmen` |

The file name contains the date and time. You can choose any other folder in
**Settings**.

## Translations

Bundled translations live in `locales/`:

- `en.toml`
- `ru.toml`
- `zh_CN.toml`
- `es_ES.toml`
- `fr_FR.toml`
- `de_DE.toml`

At runtime the app looks for overrides in:

1. `~/.local/share/record-screen/locales/<language>.toml`
2. `/usr/local/share/record-screen/locales/<language>.toml`
3. `/usr/share/record-screen/locales/<language>.toml`

The **Edit translations** menu item copies the bundled files to
`~/.local/share/record-screen/locales` and opens the folder. After editing,
choose **Reload translations**; the app re-reads the files without a restart.

## Development

Run the test suite:

```bash
cargo test
```

Check the GStreamer pipeline without a graphical session:

```bash
cargo run -- --self-test
```

Start a timed recording for testing (the portal dialog still needs a screen
selection):

```bash
cargo run -- --start --duration 15
```

Check the environment and dependencies:

```bash
cargo run -- --check
```

### Debian package

Install `cargo-deb` once, then build the package:

```bash
cargo install cargo-deb
make deb
```

The package is written to `target/debian/record-screen_<version>-1_amd64.deb`.
Its dependencies are declared in `[package.metadata.deb]` in `Cargo.toml`.

## Troubleshooting

**"GStreamer components are missing".** Install `gstreamer1.0-plugins-good`,
`gstreamer1.0-plugins-bad`, `gstreamer1.0-plugins-ugly` and
`gstreamer1.0-pipewire`.

**The portal does not show the screen picker.** Check that the portal services
and PipeWire are running:

```bash
systemctl --user status xdg-desktop-portal xdg-desktop-portal-gnome pipewire
```

**No tray icon on GNOME.** Enable the AppIndicator extension. Without it, stop
the recording from the GNOME screencast indicator.

**No system audio.** Make sure the output source has a monitor:

```bash
pactl list short sources | grep monitor
```

**Only "Dummy Output" is available on Ubuntu 22.04.** PipeWire Media Session
may not load the ALSA monitor. If `pactl list short sources` shows only
`auto_null.monitor`, create the `with-audio` marker and restart the session:

```bash
sudo touch /usr/share/pipewire/media-session.d/with-audio
systemctl --user restart pipewire-media-session
```

A real source and sink should then appear in `pactl list short sources` and
`pactl list short sinks`.

**Recording starts without sound.** The selected microphone or system source
could not be opened. The app keeps recording video and shows a notification
instead of failing. Check the available sources and choose another one:

```bash
pactl list short sources
```

**No floating timer pill on GNOME.** This is expected: GNOME does not support
`wlr-layer-shell`. The elapsed time is shown in the tray icon and the GNOME
screencast indicator.

**The area selection shows a frozen screenshot.** This is intentional. GNOME
does not allow a transparent full-screen overlay, so the app uses a frame from
the portal stream as the selection background.

**The dark theme is not applied.** Choose the appearance explicitly in
**Settings**, or check the system preference:

```bash
gsettings get org.gnome.desktop.interface color-scheme
```

## License

MIT. See [LICENSE](LICENSE).
