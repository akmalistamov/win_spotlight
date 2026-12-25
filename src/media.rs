//! Музыка и видео: то же, что Windows показывает на кнопках клавиатуры.
//! Запросы к системе могут быть медленными, поэтому идут в отдельном потоке.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[derive(Clone, Default, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Доля прослушанного от 0 до 1.
    pub progress: f32,
}

#[derive(Clone, Copy)]
pub enum Command {
    Previous,
    Toggle,
    Next,
}

pub struct Media {
    track: Arc<Mutex<Option<Track>>>,
    commands: Sender<Command>,
}

impl Media {
    pub fn start() -> Media {
        let track = Arc::new(Mutex::new(None));
        let (commands, receiver) = channel();
        let shared = track.clone();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let Ok(manager) = Manager::RequestAsync().and_then(|op| op.get()) else { return };
            loop {
                match receiver.recv_timeout(Duration::from_millis(700)) {
                    Ok(command) => {
                        if let Ok(session) = manager.GetCurrentSession() {
                            let _ = match command {
                                Command::Previous => session.TrySkipPreviousAsync().and_then(|o| o.get()),
                                Command::Toggle => session.TryTogglePlayPauseAsync().and_then(|o| o.get()),
                                Command::Next => session.TrySkipNextAsync().and_then(|o| o.get()),
                            };
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                let now = manager.GetCurrentSession().ok().and_then(|s| read(&s).ok());
                if let Ok(mut slot) = shared.lock() {
                    *slot = now;
                }
            }
        });
        Media { track, commands }
    }

    pub fn track(&self) -> Option<Track> {
        self.track.lock().ok().and_then(|t| t.clone()).filter(|t| !t.title.is_empty())
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

fn read(session: &Session) -> windows::core::Result<Track> {
    let properties = session.TryGetMediaPropertiesAsync()?.get()?;
    let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
    let timeline = session.GetTimelineProperties()?;
    let end = timeline.EndTime()?.Duration;
    let progress = if end > 0 { (timeline.Position()?.Duration as f32 / end as f32).clamp(0.0, 1.0) } else { 0.0 };
    Ok(Track {
        title: properties.Title()?.to_string(),
        artist: properties.Artist()?.to_string(),
        playing,
        progress,
    })
}
