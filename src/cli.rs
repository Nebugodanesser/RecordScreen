use std::path::{Path, PathBuf};

use clap::{Parser, ValueEnum};

use crate::paths;
use crate::settings::{AudioSource, CaptureMode, Language, VideoQuality};

/// What the command-line invocation asks the running application to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Command {
    /// Just show the main window (or start in the tray with `--hidden`).
    #[default]
    Show,
    /// Start recording immediately.
    Start,
    /// Stop the current recording.
    Stop,
    /// Start when idle, stop when recording.
    Toggle,
}

/// Per-invocation options. They are deliberately not written to
/// `settings.toml`: a script or a keyboard shortcut should not silently change
/// the preferences shown in the GUI.
#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    pub command: Command,
    pub mode: Option<CaptureMode>,
    pub audio: Option<AudioSource>,
    pub quality: Option<VideoQuality>,
    pub output: Option<PathBuf>,
    pub language: Option<Language>,
    pub duration: Option<u64>,
    pub hidden: bool,
}

#[derive(Parser, Debug, Clone)]
#[command(
    name = "record-screen",
    version,
    about = "Record your screen with microphone, system audio or no audio",
    long_about = None,
    after_help = "Examples:\n  record-screen --toggle\n  record-screen --start --mode area --duration 60\n  record-screen --check"
)]
pub struct Cli {
    /// Start recording immediately
    #[arg(long, conflicts_with_all = ["stop", "toggle"])]
    pub start: bool,

    /// Stop the current recording
    #[arg(long, conflicts_with_all = ["start", "toggle"])]
    pub stop: bool,

    /// Toggle recording: start when idle, stop when recording
    #[arg(long, conflicts_with_all = ["start", "stop"])]
    pub toggle: bool,

    /// Stop automatically after SECONDS
    #[arg(
        short = 'd',
        long,
        value_name = "SECONDS",
        value_parser = clap::value_parser!(u64).range(1..)
    )]
    pub duration: Option<u64>,

    /// Capture mode for this run
    #[arg(short = 'm', long, value_enum)]
    pub mode: Option<ModeArg>,

    /// Audio source for this run
    #[arg(short = 'a', long, value_enum)]
    pub audio: Option<AudioArg>,

    /// Video quality for this run
    #[arg(short = 'q', long, value_enum)]
    pub quality: Option<QualityArg>,

    /// Save recordings to DIR for this run
    #[arg(short = 'o', long, value_name = "DIR")]
    pub output: Option<PathBuf>,

    /// Do not show the main window; stay in the tray
    #[arg(long)]
    pub hidden: bool,

    /// Interface language for this run
    #[arg(long, value_enum, value_name = "CODE")]
    pub language: Option<LanguageArg>,

    /// Print extra diagnostics
    #[arg(short = 'v', long)]
    pub verbose: bool,

    /// Check dependencies and exit
    #[arg(long)]
    pub check: bool,

    /// Run the headless GStreamer self-test and exit
    #[arg(long, hide = true)]
    pub self_test: bool,

    /// Deprecated alias for --duration
    #[arg(long, hide = true, value_name = "SECONDS")]
    pub record_seconds: Option<u64>,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeArg {
    Fullscreen,
    Area,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioArg {
    Microphone,
    System,
    None,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityArg {
    High,
    Standard,
    Economy,
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageArg {
    System,
    En,
    Ru,
    #[value(name = "zh_CN")]
    ZhCn,
    #[value(name = "es_ES")]
    EsEs,
    #[value(name = "fr_FR")]
    FrFr,
    #[value(name = "de_DE")]
    DeDe,
}

impl Cli {
    pub fn command(&self) -> Command {
        if self.stop {
            Command::Stop
        } else if self.toggle {
            Command::Toggle
        } else if self.start || self.record_seconds.is_some() {
            Command::Start
        } else {
            Command::Show
        }
    }

    pub fn duration(&self) -> Option<u64> {
        self.duration.or(self.record_seconds)
    }

    /// Reject combinations that would otherwise be silently ignored.
    pub fn validate(&self) -> Result<(), String> {
        if self.duration.is_some() && self.record_seconds.is_some() {
            return Err("--duration and --record-seconds cannot be used together".into());
        }

        if self.stop {
            let recording_option = self.duration.is_some()
                || self.record_seconds.is_some()
                || self.mode.is_some()
                || self.audio.is_some()
                || self.quality.is_some()
                || self.output.is_some()
                || self.language.is_some()
                || self.hidden;
            if recording_option {
                return Err("--stop cannot be combined with recording options".into());
            }
        }

        if self.duration.is_some() && !self.start && !self.toggle && self.record_seconds.is_none() {
            return Err("--duration requires --start or --toggle".into());
        }

        if self.check || self.self_test {
            let other = self.start
                || self.stop
                || self.toggle
                || self.duration.is_some()
                || self.record_seconds.is_some()
                || self.mode.is_some()
                || self.audio.is_some()
                || self.quality.is_some()
                || self.output.is_some()
                || self.language.is_some()
                || self.hidden;
            if other {
                return Err("--check and --self-test cannot be combined with other options".into());
            }
        }

        Ok(())
    }

    pub fn run_options(&self) -> RunOptions {
        RunOptions {
            command: self.command(),
            mode: self.mode.map(Into::into),
            audio: self.audio.map(Into::into),
            quality: self.quality.map(Into::into),
            output: self.output.as_deref().map(absolute_path),
            language: self.language.map(Into::into),
            duration: self.duration(),
            hidden: self.hidden,
        }
    }
}

impl From<ModeArg> for CaptureMode {
    fn from(value: ModeArg) -> Self {
        match value {
            ModeArg::Fullscreen => CaptureMode::Fullscreen,
            ModeArg::Area => CaptureMode::Area,
        }
    }
}

impl From<AudioArg> for AudioSource {
    fn from(value: AudioArg) -> Self {
        match value {
            AudioArg::Microphone => AudioSource::Microphone,
            AudioArg::System => AudioSource::System,
            AudioArg::None => AudioSource::None,
        }
    }
}

impl From<QualityArg> for VideoQuality {
    fn from(value: QualityArg) -> Self {
        match value {
            QualityArg::High => VideoQuality::High,
            QualityArg::Standard => VideoQuality::Standard,
            QualityArg::Economy => VideoQuality::Economy,
        }
    }
}

impl From<LanguageArg> for Language {
    fn from(value: LanguageArg) -> Self {
        match value {
            LanguageArg::System => Language::System,
            LanguageArg::En => Language::En,
            LanguageArg::Ru => Language::Ru,
            LanguageArg::ZhCn => Language::ZhCn,
            LanguageArg::EsEs => Language::EsEs,
            LanguageArg::FrFr => Language::FrFr,
            LanguageArg::DeDe => Language::DeDe,
        }
    }
}

/// Expand `~` and make relative paths independent of the directory the
/// application happens to be started from.
fn absolute_path(path: &Path) -> PathBuf {
    let expanded = paths::expand_path(&path.to_string_lossy());
    if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(expanded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_from(std::iter::once("record-screen").chain(args.iter().copied())).unwrap()
    }

    #[test]
    fn no_arguments_shows_window() {
        let cli = parse(&[]);
        assert_eq!(cli.command(), Command::Show);
        assert!(cli.validate().is_ok());
    }

    #[test]
    fn start_with_overrides() {
        let cli = parse(&[
            "--start",
            "--mode",
            "area",
            "--audio",
            "none",
            "--quality",
            "high",
            "--duration",
            "15",
        ]);
        assert_eq!(cli.command(), Command::Start);
        let options = cli.run_options();
        assert_eq!(options.mode, Some(CaptureMode::Area));
        assert_eq!(options.audio, Some(AudioSource::None));
        assert_eq!(options.quality, Some(VideoQuality::High));
        assert_eq!(options.duration, Some(15));
        assert!(cli.validate().is_ok());
    }

    #[test]
    fn toggle_and_stop_conflict() {
        assert!(Cli::try_parse_from(["record-screen", "--toggle", "--stop"]).is_err());
    }

    #[test]
    fn duration_requires_a_command() {
        let cli = parse(&["--duration", "10"]);
        assert!(cli.validate().is_err());
    }

    #[test]
    fn record_seconds_is_an_alias_for_start_and_duration() {
        let cli = parse(&["--record-seconds", "5"]);
        assert_eq!(cli.command(), Command::Start);
        assert_eq!(cli.duration(), Some(5));
        assert!(cli.validate().is_ok());
    }

    #[test]
    fn language_codes_are_explicit() {
        let cli = parse(&["--language", "zh_CN"]);
        assert_eq!(cli.run_options().language, Some(Language::ZhCn));
        assert!(Cli::try_parse_from(["record-screen", "--language", "zh-cn"]).is_err());
    }

    #[test]
    fn hidden_and_start_can_be_combined() {
        let cli = parse(&["--start", "--hidden"]);
        assert!(cli.validate().is_ok());
        assert!(cli.run_options().hidden);
    }
}
