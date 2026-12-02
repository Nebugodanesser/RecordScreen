use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;

use crate::paths;
use crate::settings::Language;

pub const EN_TOML: &str = include_str!("../locales/en.toml");
pub const RU_TOML: &str = include_str!("../locales/ru.toml");
pub const ZH_CN_TOML: &str = include_str!("../locales/zh_CN.toml");
pub const ES_ES_TOML: &str = include_str!("../locales/es_ES.toml");
pub const FR_FR_TOML: &str = include_str!("../locales/fr_FR.toml");
pub const DE_DE_TOML: &str = include_str!("../locales/de_DE.toml");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Ru,
    ZhCn,
    EsEs,
    FrFr,
    DeDe,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ru => "ru",
            Lang::ZhCn => "zh_CN",
            Lang::EsEs => "es_ES",
            Lang::FrFr => "fr_FR",
            Lang::DeDe => "de_DE",
        }
    }

    /// Name of the folder that holds finished recordings. It follows the
    /// interface language, so an English system gets an English folder name.
    pub fn recordings_folder_name(self) -> &'static str {
        match self {
            Lang::En => "Screen Records",
            Lang::Ru => "Записи экрана",
            Lang::ZhCn => "屏幕录像",
            Lang::EsEs => "Grabaciones de pantalla",
            Lang::FrFr => "Enregistrements d'écran",
            Lang::DeDe => "Bildschirmaufnahmen",
        }
    }
}

#[derive(Clone)]
pub struct I18n {
    lang: Lang,
    strings: HashMap<String, String>,
}

impl I18n {
    pub fn load(setting: Language) -> Self {
        let lang = match setting {
            Language::System => detect_system_lang(),
            Language::En => Lang::En,
            Language::Ru => Lang::Ru,
            Language::ZhCn => Lang::ZhCn,
            Language::EsEs => Lang::EsEs,
            Language::FrFr => Lang::FrFr,
            Language::DeDe => Lang::DeDe,
        };
        Self::load_for(lang)
    }

    pub fn load_for(lang: Lang) -> Self {
        let mut strings = parse_toml(EN_TOML);
        let embedded = match lang {
            Lang::En => EN_TOML,
            Lang::Ru => RU_TOML,
            Lang::ZhCn => ZH_CN_TOML,
            Lang::EsEs => ES_ES_TOML,
            Lang::FrFr => FR_FR_TOML,
            Lang::DeDe => DE_DE_TOML,
        };
        strings.extend(parse_toml(embedded));

        // Files installed by the distribution, then per-user overrides. Later
        // files win, which makes ~/.local/share/record-screen/locales the place
        // for editing translations without rebuilding the application.
        for dir in locale_dirs() {
            let file = dir.join(format!("{}.toml", lang.code()));
            match fs::read_to_string(&file) {
                Ok(text) => match toml::from_str::<HashMap<String, String>>(&text) {
                    Ok(map) => strings.extend(map),
                    Err(error) => eprintln!(
                        "record-screen: cannot parse translation {}: {error}",
                        file.display()
                    ),
                },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => eprintln!(
                    "record-screen: cannot read translation {}: {error}",
                    file.display()
                ),
            }
        }

        Self { lang, strings }
    }

    /// The language the interface is currently rendered in.
    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn t(&self, key: &str) -> String {
        self.strings
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_string())
    }

    pub fn tf(&self, key: &str, args: &[(&str, String)]) -> String {
        let mut text = self.t(key);
        for (name, value) in args {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }

    pub fn language_index(setting: Language) -> u32 {
        match setting {
            Language::System => 0,
            Language::En => 1,
            Language::Ru => 2,
            Language::ZhCn => 3,
            Language::EsEs => 4,
            Language::FrFr => 5,
            Language::DeDe => 6,
        }
    }

    pub fn language_from_index(index: u32) -> Language {
        match index {
            1 => Language::En,
            2 => Language::Ru,
            3 => Language::ZhCn,
            4 => Language::EsEs,
            5 => Language::FrFr,
            6 => Language::DeDe,
            _ => Language::System,
        }
    }
}

fn parse_toml(text: &str) -> HashMap<String, String> {
    toml::from_str(text).unwrap_or_else(|error| {
        eprintln!("record-screen: bundled translation is invalid: {error}");
        HashMap::new()
    })
}

fn locale_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/usr/share/record-screen/locales"),
        PathBuf::from("/usr/local/share/record-screen/locales"),
    ];
    dirs.push(paths::user_locales_dir());
    dirs
}

/// Copy the bundled translations to the editable user location (without
/// overwriting existing files) and return the folder.
pub fn ensure_user_locales() -> std::io::Result<PathBuf> {
    let dir = paths::user_locales_dir();
    fs::create_dir_all(&dir)?;
    for (name, contents) in [
        ("en.toml", EN_TOML),
        ("ru.toml", RU_TOML),
        ("zh_CN.toml", ZH_CN_TOML),
        ("es_ES.toml", ES_ES_TOML),
        ("fr_FR.toml", FR_FR_TOML),
        ("de_DE.toml", DE_DE_TOML),
    ] {
        let path = dir.join(name);
        if !path.exists() {
            fs::write(path, contents)?;
        }
    }
    Ok(dir)
}

fn detect_system_lang() -> Lang {
    let variables = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"];
    for variable in variables {
        if let Ok(value) = env::var(variable) {
            for part in value.split(':') {
                let code = part
                    .split(['_', '.', '@'])
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                match code.as_str() {
                    "ru" => return Lang::Ru,
                    "en" => return Lang::En,
                    "zh" => return Lang::ZhCn,
                    "es" => return Lang::EsEs,
                    "fr" => return Lang::FrFr,
                    "de" => return Lang::DeDe,
                    _ => {}
                }
            }
        }
    }
    Lang::En
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_translations_have_same_keys() {
        let en = parse_toml(EN_TOML);
        let others = [
            ("ru", RU_TOML),
            ("zh_CN", ZH_CN_TOML),
            ("es_ES", ES_ES_TOML),
            ("fr_FR", FR_FR_TOML),
            ("de_DE", DE_DE_TOML),
        ];
        for (name, text) in others {
            let translated = parse_toml(text);
            for key in en.keys() {
                assert!(
                    translated.contains_key(key),
                    "missing {name} translation: {key}"
                );
            }
        }
    }

    #[test]
    fn language_index_roundtrips() {
        for language in [
            Language::System,
            Language::En,
            Language::Ru,
            Language::ZhCn,
            Language::EsEs,
            Language::FrFr,
            Language::DeDe,
        ] {
            assert_eq!(
                I18n::language_from_index(I18n::language_index(language)),
                language
            );
        }
    }

    #[test]
    fn every_language_loads_its_translation() {
        let cases = [
            (Language::En, "Recording"),
            (Language::Ru, "Запись"),
            (Language::ZhCn, "录制"),
            (Language::EsEs, "Grabación"),
            (Language::FrFr, "Enregistrement"),
            (Language::DeDe, "Aufnahme"),
        ];
        for (setting, expected) in cases {
            assert_eq!(I18n::load(setting).t("group_recording"), expected);
        }
    }

    #[test]
    fn placeholders_are_replaced() {
        let i18n = I18n::load_for(Lang::Ru);
        let text = i18n.tf(
            "saved_toast",
            &[("filename", "Запись экрана от 2026-12-01 15-34-24.mp4".to_string())],
        );
        assert!(text.contains("Запись экрана от 2026-12-01 15-34-24.mp4"));
        assert!(!text.contains("{filename}"));
    }

    #[test]
    fn unknown_key_falls_back_to_key() {
        let i18n = I18n::load_for(Lang::En);
        assert_eq!(i18n.t("does-not-exist"), "does-not-exist");
    }
}
