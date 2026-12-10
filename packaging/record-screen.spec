%global appid io.github.recordscreen.RecordScreen

Name:           record-screen
Version:        1.1.5
Release:        1%{?dist}
Summary:        GNOME screen recorder with microphone and system audio

License:        MIT
URL:            https://github.com/Nebugodanesser/RecordScreen
Source0:        %{url}/archive/refs/tags/v%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc
BuildRequires:  gtk4-devel
BuildRequires:  libadwaita-devel
BuildRequires:  gstreamer1-devel
BuildRequires:  gstreamer1-plugins-base-devel

Requires:       gstreamer1-plugins-base
Requires:       gstreamer1-plugins-good
Requires:       gstreamer1-plugins-bad-free
Requires:       gstreamer1-plugins-ugly
Requires:       xdg-desktop-portal
Requires:       xdg-desktop-portal-gnome
Requires:       pipewire
Requires:       pipewire-pulseaudio

Recommends:     gtk4-layer-shell
Recommends:     gnome-shell-extension-appindicator
Recommends:     openh264

%description
Record Screen is a small GNOME screen recorder written in Rust with GTK4 and
Adwaita. It records the whole screen or a selected area with microphone,
system audio or no audio and saves the result as an H.264/AAC MP4 file.

The application includes a compact main window, a settings window, a recording
timer, a tray icon, six interface languages and a command-line interface for
scripting.

%prep
%autosetup -n RecordScreen-%{version}

%build
cargo build --release --locked

%check
./target/release/record-screen --version

%install
install -Dpm0755 target/release/record-screen %{buildroot}%{_bindir}/record-screen
install -Dpm0644 data/%{appid}.desktop %{buildroot}%{_datadir}/applications/%{appid}.desktop
install -Dpm0644 data/%{appid}.metainfo.xml %{buildroot}%{_datadir}/metainfo/%{appid}.metainfo.xml
install -Dpm0644 assets/icons/scalable/apps/%{appid}.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/%{appid}.svg
install -Dpm0644 assets/icons/scalable/status/record-screen-tray.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/status/record-screen-tray.svg
for locale in locales/*.toml; do
    install -Dpm0644 "$locale" "%{buildroot}%{_datadir}/record-screen/locales/$(basename "$locale")"
done

%files
%license LICENSE
%doc README.md
%{_bindir}/record-screen
%{_datadir}/applications/%{appid}.desktop
%{_datadir}/metainfo/%{appid}.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/%{appid}.svg
%{_datadir}/icons/hicolor/scalable/status/record-screen-tray.svg
%{_datadir}/record-screen/locales/*.toml

%changelog
* Thu Dec 10 2026 Nebügodanēssēr V <nebugodanesser@vk.com> - 1.1.5-1
- Add automatic AAC encoder fallback for systems without voaacenc
- Add Fedora 45 support and RPM packaging
- Document Fedora audio, video decoder and AppIndicator setup
