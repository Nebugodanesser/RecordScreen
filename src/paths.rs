use std::env;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};

use crate::i18n::Lang;

/// Folder that holds finished recordings. The parent comes from the XDG video
/// directory (usually `~/Videos`, or a localized equivalent), and the subfolder
/// follows the interface language, for example `Screen Records` for English or
/// `Записи экрана` for Russian.
pub fn recordings_dir(lang: Lang) -> PathBuf {
    videos_dir().join(lang.recordings_folder_name())
}

/// The XDG video directory, with `~/Videos` as a fallback when the user has no
/// `user-dirs.dirs` entry for it.
pub fn videos_dir() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Videos)
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| home_dir().join("Videos"))
}

pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn config_dir() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
        .join("record-screen")
}

pub fn data_dir() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local").join("share"))
        .join("record-screen")
}

pub fn settings_path() -> PathBuf {
    config_dir().join("settings.toml")
}

pub fn user_locales_dir() -> PathBuf {
    data_dir().join("locales")
}

/// A nice, human readable form of the recordings folder for the UI.
pub fn display_path(dir: &Path) -> String {
    let home = home_dir();
    match dir.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => dir.display().to_string(),
    }
}

/// Expand a leading `~` so hand-edited settings keep working.
pub fn expand_path(value: &str) -> PathBuf {
    if value == "~" {
        home_dir()
    } else if let Some(rest) = value.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        PathBuf::from(value)
    }
}

/// The file name stem used for a recording, for example
/// `Запись экрана от 2026-12-01 15-34-24`.
pub fn recording_stem(prefix: &str, now: DateTime<Local>) -> String {
    format!("{prefix} {}", now.format("%Y-%m-%d %H-%M-%S"))
}

/// Build a unique file name such as
/// `Запись экрана от 2026-12-01 15-34-24.mp4`.
pub fn recording_path(dir: &Path, prefix: &str, now: DateTime<Local>) -> PathBuf {
    let stem = recording_stem(prefix, now);
    let mut path = dir.join(format!("{stem}.mp4"));
    let mut counter = 2u32;
    while path.exists() {
        path = dir.join(format!("{stem} ({counter}).mp4"));
        counter += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn path_contains_date_and_time() {
        let now = Local.with_ymd_and_hms(2026, 12, 1, 15, 34, 24).unwrap();
        let name = format!("{}.mp4", recording_stem("Запись экрана от", now));
        assert_eq!(name, "Запись экрана от 2026-12-01 15-34-24.mp4");
    }

    #[test]
    fn display_path_is_shortened() {
        let display = display_path(&recordings_dir(Lang::Ru));
        assert!(display.starts_with("~/"));
        assert!(display.ends_with("Записи экрана"));
    }

    #[test]
    fn folder_name_follows_interface_language() {
        let cases = [
            (Lang::En, "Screen Records"),
            (Lang::Ru, "Записи экрана"),
            (Lang::ZhCn, "屏幕录像"),
            (Lang::EsEs, "Grabaciones de pantalla"),
            (Lang::FrFr, "Enregistrements d'écran"),
            (Lang::DeDe, "Bildschirmaufnahmen"),
        ];
        for (lang, expected) in cases {
            assert_eq!(recordings_dir(lang).file_name().unwrap(), expected);
        }
        let english = display_path(&recordings_dir(Lang::En));
        assert!(english.ends_with("Screen Records"), "{english}");
        assert!(!english.contains("Записи"));
    }

    #[test]
    fn tilde_is_expanded() {
        let home = home_dir();
        assert_eq!(expand_path("~"), home);
        assert_eq!(expand_path("~/Videos"), home.join("Videos"));
        assert_eq!(expand_path("/tmp"), PathBuf::from("/tmp"));
    }

    #[test]
    fn recording_path_uses_given_folder() {
        let now = Local.with_ymd_and_hms(2026, 12, 1, 15, 34, 24).unwrap();
        let path = recording_path(Path::new("/tmp/records"), "Clip", now);
        assert_eq!(path, Path::new("/tmp/records/Clip 2026-12-01 15-34-24.mp4"));
    }
}
