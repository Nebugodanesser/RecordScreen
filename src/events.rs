use std::os::fd::OwnedFd;
use std::sync::mpsc::Sender;

/// Information returned by the XDG desktop portal for a started screen cast.
#[derive(Debug)]
pub struct CaptureInfo {
    pub fd: OwnedFd,
    pub node_id: u32,
    pub position: Option<(i32, i32)>,
    pub size: Option<(u32, u32)>,
}

/// Events sent from background threads (portal, tray, GStreamer, indicator)
/// to the GTK main thread.
#[derive(Debug)]
pub enum AppEvent {
    PortalReady(CaptureInfo),
    PortalFailed { message: String, cancelled: bool },
    PortalClosed,
    PipelinePlaying,
    PipelineEos,
    PipelineError(String),
    Stop,
    ShowWindow,
    OpenFolder,
    Quit,
    Tick(u64),
}

pub type EventSender = Sender<AppEvent>;