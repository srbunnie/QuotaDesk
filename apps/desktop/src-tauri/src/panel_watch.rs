//! Notices that the panel's page stopped answering and loads it again. WebView2 can lose its
//! page process (memory pressure, a driver reset) and leaves a blank window behind: without
//! this the panel and the tray icon would stay frozen until the app was reopened.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager};

/// A page that already answered once has its listener ready.
const ANSWER_LIMIT: Duration = Duration::from_secs(5);
/// The first load right after signing in to Windows can take long.
const LOAD_LIMIT: Duration = Duration::from_secs(60);
/// Coming back from sleep, or a busy computer, can expire the first ones before the page runs.
const ATTEMPTS: u8 = 3;
/// Without another reload for this long, the page is considered healthy again.
const CALM: Duration = Duration::from_secs(60 * 60);

/// How long to leave the page alone after the given number of reloads in a row. The first one
/// has no wait: loading already has its own limit.
fn wait_after(reloads: u32) -> Duration {
    match reloads {
        0 | 1 => Duration::ZERO,
        many => Duration::from_secs(60 << many.min(6)).min(CALM / 2),
    }
}

pub struct PanelWatch {
    answers: tokio::sync::watch::Sender<u64>,
    loaded: AtomicBool,
    checking: tokio::sync::Mutex<()>,
    reloads: AtomicU64,
    /// The last reload and how many came one after the other.
    streak: Mutex<Option<(Instant, u32)>>,
}

impl Default for PanelWatch {
    fn default() -> Self {
        Self {
            answers: tokio::sync::watch::channel(0).0,
            loaded: AtomicBool::new(false),
            checking: tokio::sync::Mutex::new(()),
            reloads: AtomicU64::new(0),
            streak: Mutex::new(None),
        }
    }
}

impl PanelWatch {
    pub fn reloads(&self) -> u64 {
        self.reloads.load(Ordering::Acquire)
    }

    fn answered(&self) {
        self.loaded.store(true, Ordering::Release);
        self.answers
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    fn streak(&self) -> std::sync::MutexGuard<'_, Option<(Instant, u32)>> {
        self.streak
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn waiting(&self) -> bool {
        self.streak()
            .is_some_and(|(last, reloads)| last.elapsed() < wait_after(reloads))
    }

    /// Asks the page for a sign of life. `reload` runs only when every question went unanswered.
    /// In the background, a page that keeps failing is reloaded less and less often; the owner
    /// opening the panel always gets a new try.
    async fn check(
        &self,
        by_owner: bool,
        answer_limit: Duration,
        load_limit: Duration,
        ask: impl Fn(),
        reload: impl FnOnce(),
    ) {
        let Ok(_checking) = self.checking.try_lock() else {
            return;
        };
        if !by_owner && self.waiting() {
            return;
        }
        let mut answers = self.answers.subscribe();
        for _ in 0..ATTEMPTS {
            let limit = if self.loaded.load(Ordering::Acquire) {
                answer_limit
            } else {
                // The whole load gets one limit, whatever the number of questions.
                load_limit / u32::from(ATTEMPTS)
            };
            ask();
            if tokio::time::timeout(limit, answers.changed()).await.is_ok() {
                return;
            }
        }
        self.loaded.store(false, Ordering::Release);
        self.reloads.fetch_add(1, Ordering::AcqRel);
        let mut streak = self.streak();
        let before = streak.map_or(
            0,
            |(last, count)| if last.elapsed() < CALM { count } else { 0 },
        );
        *streak = Some((Instant::now(), before + 1));
        drop(streak);
        reload();
    }
}

/// Called by the page as soon as it runs and whenever it is asked. Tells it whether the panel is
/// open: WebView2 reports a window that started hidden as visible, and the page would go on
/// drawing the office for nobody.
#[tauri::command]
pub fn panel_alive(window: tauri::WebviewWindow, watch: tauri::State<'_, PanelWatch>) -> bool {
    watch.answered();
    window.is_visible().unwrap_or(true)
}

pub fn check_in_background(app: &tauri::AppHandle, by_owner: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let watch = app.state::<PanelWatch>();
        watch
            .check(
                by_owner,
                ANSWER_LIMIT,
                LOAD_LIMIT,
                || {
                    let _ = app.emit_to("main", "quotadesk:panel-check", ());
                },
                || {
                    // A lost page never says that its dialog closed.
                    crate::forget_open_modal(&app);
                    for label in ["main", "edge-dock"] {
                        if let Some(window) = app.get_webview_window(label) {
                            let _ = window.reload();
                        }
                    }
                },
            )
            .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const SHORT: Duration = Duration::from_millis(20);
    const LONG: Duration = Duration::from_millis(400);

    #[test]
    fn a_page_that_answers_is_left_alone() {
        tauri::async_runtime::block_on(async {
            let watch = PanelWatch::default();
            let asked = Cell::new(0);
            let ask = || {
                asked.set(asked.get() + 1);
                watch.answered();
            };
            watch
                .check(false, SHORT, SHORT, ask, || panic!("reloaded"))
                .await;
            assert_eq!((asked.get(), watch.reloads()), (1, 0));
        });
    }

    #[test]
    fn two_missed_answers_are_not_enough_to_reload() {
        tauri::async_runtime::block_on(async {
            let watch = PanelWatch::default();
            watch.answered();
            let asked = Cell::new(0);
            let ask = || {
                asked.set(asked.get() + 1);
                if asked.get() == 3 {
                    watch.answered();
                }
            };
            watch
                .check(false, SHORT, LONG, ask, || panic!("reloaded"))
                .await;
            assert_eq!((asked.get(), watch.reloads()), (3, 0));
        });
    }

    #[test]
    fn a_silent_page_is_reloaded_once_and_gets_time_to_load_again() {
        tauri::async_runtime::block_on(async {
            let watch = PanelWatch::default();
            watch.answered();
            let reloaded = Cell::new(0);
            let started = std::time::Instant::now();
            watch
                .check(
                    false,
                    SHORT,
                    LONG,
                    || {},
                    || reloaded.set(reloaded.get() + 1),
                )
                .await;
            assert_eq!((reloaded.get(), watch.reloads()), (1, 1));
            assert!(
                started.elapsed() < LONG,
                "a loaded page has the short limit"
            );

            // The page is loading: the same short silence is not a failure now.
            let load = async {
                tokio::time::sleep(SHORT * 4).await;
                watch.answered();
            };
            let check = watch.check(
                false,
                SHORT,
                LONG,
                || {},
                || panic!("reloaded while loading"),
            );
            tokio::join!(check, load);
            assert_eq!(watch.reloads(), 1);
        });
    }

    #[test]
    fn two_checks_at_once_do_not_reload_twice() {
        tauri::async_runtime::block_on(async {
            let watch = PanelWatch::default();
            let reloaded = Cell::new(0);
            let reload = || reloaded.set(reloaded.get() + 1);
            tokio::join!(
                watch.check(false, SHORT, SHORT, || {}, reload),
                watch.check(false, SHORT, SHORT, || {}, reload)
            );
            assert_eq!(reloaded.get(), 1);
        });
    }

    #[test]
    fn a_page_that_keeps_failing_is_reloaded_less_often_but_always_for_the_owner() {
        tauri::async_runtime::block_on(async {
            let watch = PanelWatch::default();
            let check = |by_owner| watch.check(by_owner, SHORT, SHORT, || {}, || {});
            check(false).await;
            check(false).await;
            assert_eq!(watch.reloads(), 2);
            // Twice in a row: the next minutes are left alone.
            check(false).await;
            assert_eq!(watch.reloads(), 2);
            check(true).await;
            assert_eq!(watch.reloads(), 3);
            // Long after the last one, it starts over.
            let long_ago = Instant::now().checked_sub(CALM);
            *watch.streak() = long_ago.map(|at| (at, 9));
            check(false).await;
            assert_eq!(watch.reloads(), 4);
            assert!(long_ago.is_none() || watch.streak().unwrap().1 == 1);
        });
        let minutes: Vec<_> = (1..9).map(|n| wait_after(n).as_secs() / 60).collect();
        assert_eq!(minutes, [0, 4, 8, 16, 30, 30, 30, 30]);
    }

    #[test]
    fn the_page_answers_as_it_loads_and_when_asked() {
        // Without its side of the contract a healthy panel would be reloaded forever.
        let page = include_str!("../../ui/loft.js");
        assert!(page.contains(r#"invoke("panel_alive")"#));
        assert!(page.contains(r#"listen("quotadesk:panel-check""#));
    }
}
