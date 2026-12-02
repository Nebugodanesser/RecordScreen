use std::fs;
use std::io;

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureMode {
    #[default]
    Fullscreen,
    Area,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioSource {
    #[default]
    Microphone,
    System,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    En,
    Ru,
    #[serde(rename = "zh_CN")]
    ZhCn,
    #[serde(rename = "es_ES")]
    EsEs,
    #[serde(rename = "fr_FR")]
    FrFr,
    #[serde(rename = "de_DE")]
    DeDe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoQuality {
    High,
    #[default]
    Standard,
    Economy,
}

impl VideoQuality {
    /// Target H.264 bitrate in kbit/s.
    pub fn bitrate(self) -> u32 {
        match self {
            VideoQuality::High => 12_000,
            VideoQuality::Standard => 8_000,
            VideoQuality::Economy => 4_000,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub capture_mode: CaptureMode,
    pub audio_source: AudioSource,
    pub appearance: Appearance,
    pub language: Language,
    pub quality: VideoQuality,
    /// Custom recordings folder chosen in the save dialog. `None` means the
    /// default language-dependent folder inside the XDG video directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_folder: Option<String>,
}

impl Settings {
    pub fn load() -> Self {
        let path = paths::settings_path();
        match fs::read_to_string(&path) {
            Ok(text) => match toml::from_str(&text) {
                Ok(settings) => settings,
                Err(error) => {
                    eprintln!("record-screen: cannot parse {}: {error}", path.display());
                    Self::default()
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                eprintln!("record-screen: cannot read {}: {error}", path.display());
                Self::default()
            }
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let path = paths::settings_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, text)?;
        fs::rename(tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_empty_config_uses_defaults() {
        let settings: Settings = toml::from_str("").unwrap();
        assert_eq!(settings.capture_mode, CaptureMode::Fullscreen);
        assert_eq!(settings.audio_source, AudioSource::Microphone);
        assert_eq!(settings.appearance, Appearance::System);
        assert_eq!(settings.language, Language::System);
        assert_eq!(settings.quality, VideoQuality::Standard);
        assert!(settings.save_folder.is_none());
    }

    #[test]
    fn config_roundtrip() {
        let settings = Settings {
            capture_mode: CaptureMode::Area,
            audio_source: AudioSource::System,
            appearance: Appearance::Dark,
            language: Language::Ru,
            quality: VideoQuality::Economy,
            save_folder: Some("/home/user/Records".to_string()),
        };
        let text = toml::to_string(&settings).unwrap();
        let parsed: Settings = toml::from_str(&text).unwrap();
        assert_eq!(parsed.capture_mode, CaptureMode::Area);
        assert_eq!(parsed.audio_source, AudioSource::System);
        assert_eq!(parsed.appearance, Appearance::Dark);
        assert_eq!(parsed.language, Language::Ru);
        assert_eq!(parsed.quality, VideoQuality::Economy);
        assert_eq!(parsed.save_folder.as_deref(), Some("/home/user/Records"));
    }

    #[test]
    fn no_audio_roundtrip() {
        let settings = Settings {
            audio_source: AudioSource::None,
            ..Default::default()
        };
        let text = toml::to_string(&settings).unwrap();
        assert!(text.contains("audio_source = \"none\""), "{text}");
        let parsed: Settings = toml::from_str(&text).unwrap();
        assert_eq!(parsed.audio_source, AudioSource::None);
    }

    #[test]
    fn language_codes_roundtrip() {
        let cases = [
            ("en", Language::En),
            ("ru", Language::Ru),
            ("zh_CN", Language::ZhCn),
            ("es_ES", Language::EsEs),
            ("fr_FR", Language::FrFr),
            ("de_DE", Language::DeDe),
        ];
        for (code, language) in cases {
            let parsed: Settings = toml::from_str(&format!("language = \"{code}\"")).unwrap();
            assert_eq!(parsed.language, language, "parsing {code}");
            let text = toml::to_string(&Settings {
                language,
                ..Default::default()
            })
            .unwrap();
            assert!(
                text.contains(&format!("language = \"{code}\"")),
                "serializing {code}: {text}"
            );
        }
    }

    #[test]
    fn quality_sets_distinct_bitrates() {
        assert!(VideoQuality::High.bitrate() > VideoQuality::Standard.bitrate());
        assert!(VideoQuality::Standard.bitrate() > VideoQuality::Economy.bitrate());
    }

    #[test]
    fn default_save_folder_is_omitted_from_config() {
        let settings = Settings::default();
        let text = toml::to_string(&settings).unwrap();
        assert!(!text.contains("save_folder"), "{text}");
    }
}
