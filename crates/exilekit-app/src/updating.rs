// SPDX-License-Identifier: AGPL-3.0-only
//! The newer version in the banner: downloaded and installed after a click. The app closes for it only while it is in front, so never
//! in the middle of the game.
use crate::window::AppWindow;
use exilekit::{stash_jobs, update, version::Release};
use gpui::{Context, Window};
use serde_json::{Map, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
};

pub enum Updating {
    No,
    Loading(Download),
    Ready(PathBuf),
    Failed(String),
}

pub struct Download {
    got: Arc<AtomicU64>,
    /// The part in percent that the banner shows.
    shown: u64,
    stop: Arc<AtomicBool>,
    done: Receiver<Result<PathBuf, String>>,
}

impl Drop for Download {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn program_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)).unwrap_or_default()
}

impl Updating {
    /// The words of the banner, and the button that goes on with it, if there is one. installed: this app can replace itself.
    pub fn says(&self, release: &Release, installed: bool) -> (String, Option<&'static str>) {
        let version = &release.version;
        match self {
            Updating::Loading(load) => (format!("Downloading version {version}: {}%", load.shown), None),
            Updating::Ready(_) => (format!("Version {version} is ready. The app closes and opens again."), Some("Install now")),
            Updating::Failed(why) => (format!("Version {version} could not be installed: {why}"), Some("Try again")),
            Updating::No => (format!("Version {version} is out."), (installed && release.installer.is_some()).then_some("Update now")),
        }
    }
}

impl AppWindow {
    pub(crate) fn download_update(&mut self) {
        let Some(installer) = self.version_banner.as_ref().and_then(|release| release.installer.clone()) else { return };
        let (tx, done) = mpsc::channel();
        let (got, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let (told, stopped) = (got.clone(), stop.clone());
        let _ = std::thread::Builder::new().name("update".into()).spawn(move || {
            let progress = |bytes| {
                told.store(bytes, Ordering::Relaxed);
                !stopped.load(Ordering::Relaxed)
            };
            let _ = tx.send(update::download(&installer, &update::folder(), progress));
        });
        self.update = Updating::Loading(Download { got, shown: 0, stop, done });
    }

    /// Whether the banner changed.
    pub(crate) fn poll_update(&mut self, cx: &mut Context<Self>) -> bool {
        let Updating::Loading(load) = &mut self.update else { return false };
        match load.done.try_recv() {
            Ok(Ok(file)) => {
                self.update = Updating::Ready(file);
                if let Some(window) = cx.active_window().and_then(|window| window.downcast::<AppWindow>()) {
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |app, window, cx| app.install_update(window, cx));
                    });
                }
                true
            }
            Ok(Err(why)) => {
                self.update = Updating::Failed(why);
                true
            }
            Err(TryRecvError::Disconnected) => {
                self.update = Updating::Failed("the download ended".into());
                true
            }
            Err(TryRecvError::Empty) => {
                let size = self.version_banner.as_ref().and_then(|release| release.installer.as_ref()).map_or(1, |installer| installer.size);
                let now = load.got.load(Ordering::Relaxed) * 100 / size.max(1);
                std::mem::replace(&mut load.shown, now) != now
            }
        }
    }

    /// Starts the installer and closes the app, which opens again at the end.
    pub(crate) fn install_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Updating::Ready(file) = &self.update else { return };
        match update::start(file, &program_dir()) {
            Ok(()) => {
                self.shutdown(window);
                cx.quit();
            }
            Err(why) => self.update = Updating::Failed(why),
        }
    }

    /// Keeps where the window was and ends what the app does.
    pub fn shutdown(&mut self, window: &Window) {
        let b = window.bounds();
        let rect = [b.origin.x, b.origin.y, b.size.width, b.size.height].map(|side| f32::from(side).round() as i32);
        let _ = stash_jobs::remember(&self.home.join("data"), &Map::from_iter([("window".to_owned(), json!(rect))]));
        self.end_work();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exilekit::version::Installer;

    #[test]
    fn only_an_installed_app_offers_to_update() {
        let installer = Some(Installer { url: String::new(), size: 1, sha256: String::new() });
        let release = Release { version: "9.0.0".into(), page: String::new(), installer };
        assert_eq!(Updating::No.says(&release, true), ("Version 9.0.0 is out.".into(), Some("Update now")));
        assert_eq!(Updating::No.says(&release, false).1, None);
        assert_eq!(Updating::No.says(&Release { installer: None, ..release.clone() }, true).1, None);
        assert_eq!(Updating::Failed("x".into()).says(&release, true).1, Some("Try again"));
    }
}
