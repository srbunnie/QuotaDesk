use crate::codex::QuotaSnapshot;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

const NOTIFICATION_COOLDOWN_SECONDS: i64 = 60 * 60;

#[derive(Clone)]
struct SeenWindow {
    used_percent: f64,
    resets_at: Option<i64>,
}

struct Renewal {
    #[cfg(feature = "native-notifications")]
    provider_name: String,
    window_label: String,
}

#[derive(Default)]
struct RenewalWatcher {
    seen: HashMap<(String, String), SeenWindow>,
    last_notified: HashMap<(String, String), i64>,
}

impl RenewalWatcher {
    fn observe(
        &mut self,
        provider_id: &str,
        provider_name: &str,
        snapshot: &QuotaSnapshot,
        now: i64,
    ) -> Vec<Renewal> {
        let provider_id = provider_id.to_ascii_lowercase();
        if provider_id == "antigravity" || snapshot.stale || snapshot.error.is_some() {
            return Vec::new();
        }

        let current = snapshot
            .windows
            .iter()
            .filter(|window| is_renewal_window(&window.label))
            .map(|window| (window_key(&window.label), window))
            .collect::<HashMap<_, _>>();
        let current_keys = current.keys().cloned().collect::<HashSet<_>>();
        let mut renewals = Vec::new();

        // Some providers stop returning a quota window after its exact reset time.
        let expired_missing = self
            .seen
            .iter()
            .filter(|((provider, label), seen)| {
                provider == &provider_id
                    && !current_keys.contains(label)
                    && seen.used_percent >= 1.0
                    && seen.resets_at.is_some_and(|at| at <= now)
            })
            .map(|((_, label), _)| label.clone())
            .collect::<Vec<_>>();
        for label in expired_missing {
            let key = (provider_id.clone(), label.clone());
            self.record_renewal(&key, now, &mut renewals, provider_name, &label);
            self.seen.insert(
                key,
                SeenWindow {
                    used_percent: 0.0,
                    resets_at: None,
                },
            );
        }

        for (label, window) in current {
            let key = (provider_id.clone(), label.clone());
            let previous = self.seen.get(&key).cloned();
            let renewed_by_time = previous.as_ref().is_some_and(|seen| {
                seen.used_percent >= 1.0 && seen.resets_at.is_some_and(|at| at <= now)
            });
            let renewed_by_drop = previous.as_ref().is_some_and(|seen| {
                seen.used_percent >= 1.0
                    && window.used_percent <= seen.used_percent - 3.0
                    && (window.used_percent <= 2.0
                        || seen.used_percent - window.used_percent >= 15.0)
            });
            if renewed_by_time || renewed_by_drop {
                self.record_renewal(&key, now, &mut renewals, provider_name, &label);
            }
            self.seen.insert(
                key,
                SeenWindow {
                    used_percent: window.used_percent,
                    resets_at: window.resets_at.filter(|at| *at > now),
                },
            );
        }
        renewals
    }

    fn record_renewal(
        &mut self,
        key: &(String, String),
        now: i64,
        renewals: &mut Vec<Renewal>,
        _provider_name: &str,
        window_label: &str,
    ) {
        let allowed = self
            .last_notified
            .get(key)
            .is_none_or(|last| now.saturating_sub(*last) > NOTIFICATION_COOLDOWN_SECONDS);
        self.last_notified.insert(key.clone(), now);
        if allowed {
            renewals.push(Renewal {
                #[cfg(feature = "native-notifications")]
                provider_name: _provider_name.to_owned(),
                window_label: display_window(window_label),
            });
        }
    }
}

pub struct RenewalNotifications {
    app: tauri::AppHandle,
    enabled: AtomicBool,
    watcher: Mutex<RenewalWatcher>,
}

impl RenewalNotifications {
    pub fn new(app: tauri::AppHandle, enabled: bool) -> Self {
        Self {
            app,
            enabled: AtomicBool::new(enabled),
            watcher: Mutex::new(RenewalWatcher::default()),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn observe(&self, provider_id: &str, provider_name: &str, snapshot: &QuotaSnapshot) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let mut watcher = self
            .watcher
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let renewals = watcher.observe(provider_id, provider_name, snapshot, now);
        drop(watcher);
        if self.enabled.load(Ordering::Relaxed) && !renewals.is_empty() {
            show_notifications(&self.app, &renewals);
        }
    }
}

fn is_renewal_window(label: &str) -> bool {
    let normalized = label.to_ascii_lowercase();
    normalized.contains("semanal")
        || normalized.contains("weekly")
        || normalized.contains("5 horas")
        || normalized.contains("5-hour")
        || normalized.contains("5h")
}

fn window_key(label: &str) -> String {
    label.trim().to_ascii_lowercase()
}

fn display_window(label: &str) -> String {
    let normalized = label.to_ascii_lowercase();
    if normalized.contains("semanal") || normalized.contains("weekly") {
        "semanal".into()
    } else {
        "de 5 horas".into()
    }
}

#[cfg(feature = "native-notifications")]
fn show_notifications(app: &tauri::AppHandle, renewals: &[Renewal]) {
    use tauri_plugin_notification::NotificationExt;

    let title = if renewals.len() == 1 {
        format!("Cota renovada · {}", renewals[0].provider_name)
    } else {
        "Cotas renovadas".to_owned()
    };
    let body = renewals
        .iter()
        .map(|renewal| {
            format!(
                "{}: janela {} disponível novamente",
                renewal.provider_name, renewal.window_label
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let _ = app.notification().builder().title(title).body(body).show();
}

#[cfg(not(feature = "native-notifications"))]
fn show_notifications(_app: &tauri::AppHandle, _renewals: &[Renewal]) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex::QuotaWindow;

    fn snapshot(label: &str, used_percent: f64, resets_at: Option<i64>) -> QuotaSnapshot {
        QuotaSnapshot {
            windows: vec![QuotaWindow {
                label: label.into(),
                group: None,
                amount: None,
                used_percent,
                resets_at,
            }],
            ..QuotaSnapshot::default()
        }
    }

    #[test]
    fn does_not_announce_first_sample_or_small_usage_fluctuations() {
        let mut watcher = RenewalWatcher::default();
        assert!(
            watcher
                .observe("codex", "Codex", &snapshot("Semanal", 80.0, None), 100)
                .is_empty()
        );
        assert!(
            watcher
                .observe("codex", "Codex", &snapshot("Semanal", 75.0, None), 200)
                .is_empty()
        );
    }

    #[test]
    fn detects_usage_drop_and_suppresses_repeat_notifications_for_one_hour() {
        let mut watcher = RenewalWatcher::default();
        watcher.observe(
            "claude",
            "Claude Code",
            &snapshot("5 horas", 82.0, None),
            100,
        );
        assert_eq!(
            watcher
                .observe(
                    "claude",
                    "Claude Code",
                    &snapshot("5 horas", 1.0, None),
                    200
                )
                .len(),
            1
        );
        assert!(
            watcher
                .observe(
                    "claude",
                    "Claude Code",
                    &snapshot("5 horas", 75.0, None),
                    300
                )
                .is_empty()
        );
    }

    #[test]
    fn detects_exact_reset_even_when_provider_drops_the_window() {
        let mut watcher = RenewalWatcher::default();
        watcher.observe("codex", "Codex", &snapshot("Semanal", 95.0, Some(200)), 100);
        let renewed = watcher.observe("codex", "Codex", &QuotaSnapshot::default(), 201);
        assert_eq!(renewed.len(), 1);
        assert_eq!(renewed[0].window_label, "semanal");
    }

    #[test]
    fn ignores_antigravity_group_changes_and_stale_samples() {
        let mut watcher = RenewalWatcher::default();
        watcher.observe(
            "antigravity",
            "Antigravity",
            &snapshot("Semanal", 90.0, None),
            100,
        );
        assert!(
            watcher
                .observe(
                    "antigravity",
                    "Antigravity",
                    &snapshot("Semanal", 0.0, None),
                    200
                )
                .is_empty()
        );
        watcher.observe("codex", "Codex", &snapshot("Semanal", 90.0, None), 100);
        let stale = QuotaSnapshot {
            stale: true,
            ..snapshot("Semanal", 0.0, None)
        };
        assert!(watcher.observe("codex", "Codex", &stale, 200).is_empty());
    }
}
