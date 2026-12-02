use std::sync::{Arc, OnceLock};

use ksni::menu::StandardItem;
use ksni::{MenuItem, ToolTip, TrayMethods};
use tokio::runtime::Runtime;

use crate::events::{AppEvent, EventSender};
use crate::i18n::I18n;

/// Full-colour vector icon installed into the hicolor theme. The panel draws
/// it directly instead of rasterising this program's pixmap.
const TRAY_ICON_NAME: &str = "record-screen-tray";

#[derive(Clone)]
pub struct TrayLabels {
    pub ready: String,
    pub recording: String,
    pub stop: String,
    pub show: String,
    pub open_folder: String,
    pub quit: String,
    pub tooltip_idle: String,
    pub tooltip_recording: String,
}

impl TrayLabels {
    pub fn from_i18n(i18n: &I18n) -> Self {
        Self {
            ready: i18n.t("tray_ready"),
            recording: i18n.t("tray_recording"),
            stop: i18n.t("tray_stop"),
            show: i18n.t("tray_show"),
            open_folder: i18n.t("tray_open_folder"),
            quit: i18n.t("tray_quit"),
            tooltip_idle: i18n.t("tooltip_idle"),
            tooltip_recording: i18n.t("tooltip_recording"),
        }
    }

    fn recording_text(&self, elapsed: &str) -> String {
        self.recording.replace("{time}", elapsed)
    }

    fn tooltip_text(&self, elapsed: &str) -> String {
        self.tooltip_recording.replace("{time}", elapsed)
    }
}

pub struct Tray {
    pub labels: TrayLabels,
    pub recording: bool,
    pub elapsed: String,
    event_tx: EventSender,
}

impl ksni::Tray for Tray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "record-screen".to_string()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn title(&self) -> String {
        if self.recording {
            self.labels.recording_text(&self.elapsed)
        } else {
            self.labels.ready.clone()
        }
    }

    fn status(&self) -> ksni::Status {
        if self.recording {
            ksni::Status::NeedsAttention
        } else {
            ksni::Status::Active
        }
    }

    fn icon_name(&self) -> String {
        // A themed SVG icon is rendered by the panel as a vector, so the red
        // dot stays crisp at any size. The pixmap below is only a fallback for
        // hosts that ignore IconName.
        TRAY_ICON_NAME.to_string()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![tray_icon()]
    }

    fn attention_icon_name(&self) -> String {
        // While recording the item reports NeedsAttention, and panels then
        // prefer AttentionIcon* over the normal icon. Without this the
        // indicator falls back to a placeholder (three dots).
        TRAY_ICON_NAME.to_string()
    }

    fn attention_icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![tray_icon()]
    }

    fn tool_tip(&self) -> ToolTip {
        let description = if self.recording {
            self.labels.tooltip_text(&self.elapsed)
        } else {
            self.labels.tooltip_idle.clone()
        };
        ToolTip {
            icon_name: TRAY_ICON_NAME.to_string(),
            icon_pixmap: vec![tray_icon()],
            title: self.labels.ready.clone(),
            description,
            ..Default::default()
        }
    }

    fn x_ayatana_label(&self) -> String {
        if self.recording {
            self.elapsed.clone()
        } else {
            String::new()
        }
    }

    fn x_ayatana_label_guide(&self) -> String {
        "00:00".to_string()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.event_tx.send(AppEvent::ShowWindow);
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        let _ = self.event_tx.send(AppEvent::ShowWindow);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = Vec::new();

        if self.recording {
            items.push(
                StandardItem {
                    label: self.labels.recording_text(&self.elapsed),
                    enabled: false,
                    icon_name: "media-record-symbolic".to_string(),
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                StandardItem {
                    label: self.labels.stop.clone(),
                    icon_name: "media-playback-stop-symbolic".to_string(),
                    activate: Box::new(|tray: &mut Self| {
                        let _ = tray.event_tx.send(AppEvent::Stop);
                    }),
                    ..Default::default()
                }
                .into(),
            );
            items.push(MenuItem::Separator);
        }

        items.push(
            StandardItem {
                label: self.labels.show.clone(),
                icon_name: "window-new-symbolic".to_string(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.event_tx.send(AppEvent::ShowWindow);
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: self.labels.open_folder.clone(),
                icon_name: "folder-open-symbolic".to_string(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.event_tx.send(AppEvent::OpenFolder);
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: self.labels.quit.clone(),
                icon_name: "application-exit-symbolic".to_string(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.event_tx.send(AppEvent::Quit);
                }),
                ..Default::default()
            }
            .into(),
        );

        items
    }
}

pub fn spawn(
    runtime: &Runtime,
    event_tx: EventSender,
    labels: TrayLabels,
) -> Option<Arc<ksni::Handle<Tray>>> {
    let tray = Tray {
        labels,
        recording: false,
        elapsed: "00:00".to_string(),
        event_tx,
    };
    match runtime.block_on(tray.assume_sni_available(true).spawn()) {
        Ok(handle) => Some(Arc::new(handle)),
        Err(error) => {
            eprintln!("record-screen: tray icon is unavailable: {error}");
            None
        }
    }
}

pub fn update(
    handle: &Arc<ksni::Handle<Tray>>,
    labels: TrayLabels,
    recording: bool,
    elapsed: String,
) {
    let handle = Arc::clone(handle);
    glib::spawn_future_local(async move {
        handle
            .update(move |tray| {
                tray.labels = labels;
                tray.recording = recording;
                tray.elapsed = elapsed;
            })
            .await;
    });
}

/// A 48×48 antialiased red circle, in ARGB32 network byte order. It mirrors
/// `record-screen-tray.svg` for hosts that only understand IconPixmap.
fn tray_icon() -> ksni::Icon {
    static ICON: OnceLock<ksni::Icon> = OnceLock::new();
    ICON.get_or_init(|| {
        const SIZE: i32 = 48;
        let center = (SIZE as f32 - 1.0) / 2.0;
        let radius = 21.0f32;
        let mut data = vec![0u8; (SIZE * SIZE * 4) as usize];
        for y in 0..SIZE {
            for x in 0..SIZE {
                let dx = x as f32 - center;
                let dy = y as f32 - center;
                let distance = (dx * dx + dy * dy).sqrt();
                let alpha = ((radius - distance + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                let index = ((y * SIZE + x) * 4) as usize;
                data[index] = alpha;
                data[index + 1] = 0xe0;
                data[index + 2] = 0x1b;
                data[index + 3] = 0x24;
            }
        }
        ksni::Icon {
            width: SIZE,
            height: SIZE,
            data,
        }
    })
    .clone()
}
