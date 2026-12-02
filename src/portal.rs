use std::sync::Mutex;

use ashpd::desktop::PersistMode;
use ashpd::desktop::screencast::{
    CursorMode, Screencast, SelectSourcesOptions, SourceType, StartCastOptions,
};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::oneshot;

use crate::events::{AppEvent, CaptureInfo, EventSender};

/// Owns the async reactor used for the portal and the tray. GTK stays on the
/// main thread; portal events are delivered through the `AppEvent` channel.
pub struct AsyncService {
    runtime: Runtime,
    close_tx: Mutex<Option<oneshot::Sender<()>>>,
    event_tx: EventSender,
}

impl AsyncService {
    pub fn new(event_tx: EventSender) -> Result<Self, String> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("record-screen-async")
            .build()
            .map_err(|error| format!("cannot create async runtime: {error}"))?;
        Ok(Self {
            runtime,
            close_tx: Mutex::new(None),
            event_tx,
        })
    }

    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    /// Ask the portal task to close the current screen cast session.
    pub fn close_capture(&self) {
        if let Some(tx) = self.close_tx.lock().unwrap().take() {
            let _ = tx.send(());
        }
    }

    /// Start a new screen cast. GNOME shows its source chooser dialog while
    /// this is running.
    pub fn start_capture(&self) {
        self.close_capture();

        let (close_tx, close_rx) = oneshot::channel();
        *self.close_tx.lock().unwrap() = Some(close_tx);

        let event_tx = self.event_tx.clone();
        self.runtime.spawn(async move {
            match open_capture().await {
                Ok((session, info)) => {
                    // Subscribe before announcing the stream so a session that
                    // GNOME closes from its screen-sharing indicator is not
                    // missed. Without this the recorder only sees the stream
                    // disappear and reports the file as partial.
                    let closed = session.receive_closed().await;

                    if event_tx.send(AppEvent::PortalReady(info)).is_err() {
                        let _ = session.close().await;
                        return;
                    }

                    match closed {
                        Ok(closed) => {
                            futures_util::pin_mut!(closed);
                            tokio::select! {
                                _ = close_rx => {}
                                _ = futures_util::StreamExt::next(&mut closed) => {
                                    let _ = event_tx.send(AppEvent::PortalClosed);
                                }
                            }
                        }
                        Err(error) => {
                            eprintln!(
                                "record-screen: cannot watch portal session: {error}"
                            );
                            let _ = close_rx.await;
                        }
                    }

                    if let Err(error) = session.close().await {
                        // When the recording is stopped from GNOME Shell's own
                        // screen-sharing indicator, GNOME closes the portal
                        // session first and our close call finds it gone. That
                        // is the expected path, not a failure worth reporting.
                        let text = error.to_string();
                        if !text.contains("UnknownMethod") {
                            eprintln!("record-screen: cannot close portal session: {error}");
                        }
                    }
                }
                Err(error) => {
                    let cancelled = is_cancelled(&error);
                    let _ = event_tx.send(AppEvent::PortalFailed {
                        message: error.to_string(),
                        cancelled,
                    });
                }
            }
        });
    }
}

fn is_cancelled(error: &ashpd::Error) -> bool {
    matches!(
        error,
        ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)
    ) || matches!(
        error,
        ashpd::Error::Portal(ashpd::PortalError::Cancelled(_))
    )
}

async fn open_capture() -> Result<(ashpd::desktop::Session<Screencast>, CaptureInfo), ashpd::Error>
{
    let screencast = Screencast::new().await?;
    let session = screencast.create_session(Default::default()).await?;

    // Only request the embedded cursor when the backend advertises it. Some
    // portal versions report an empty `AvailableCursorModes` set and reject the
    // whole request if a mode is requested anyway.
    let mut select = SelectSourcesOptions::default()
        .set_sources(SourceType::MONITOR)
        .set_multiple(false)
        .set_persist_mode(PersistMode::DoNot);
    if let Ok(modes) = screencast.available_cursor_modes().await {
        if modes.contains(CursorMode::EMBEDDED) {
            select = select.set_cursor_mode(CursorMode::EMBEDDED);
        }
    }
    screencast
        .select_sources(&session, select)
        .await?
        .response()?;

    let streams = screencast
        .start(&session, None, StartCastOptions::default())
        .await?
        .response()?;

    let stream = streams
        .streams()
        .first()
        .ok_or_else(|| ashpd::Error::NoResponse)?;

    let node_id = stream.pipe_wire_node_id();
    let position = stream.position();
    let size = stream.size().and_then(|(width, height)| {
        if width > 0 && height > 0 {
            Some((width as u32, height as u32))
        } else {
            None
        }
    });

    let fd = screencast
        .open_pipe_wire_remote(&session, Default::default())
        .await?;

    crate::logging::log(format!(
        "portal stream node={node_id} position={position:?} size={size:?}"
    ));

    Ok((
        session,
        CaptureInfo {
            fd,
            node_id,
            position,
            size,
        },
    ))
}
