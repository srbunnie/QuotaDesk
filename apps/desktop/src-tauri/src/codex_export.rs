//! Publishes the Codex reading to the local file that agents consult.
//!
//! Nothing is written until the owner opts in through `access.json`, and a balance only
//! leaves this module when the app-server confirmed the opted-in login around the reading.

use crate::codex_projection::general_windows;
use crate::codex_rpc::{Identity, QuotaReading};
use quotadesk_quota_reader::{
    CodexBinding, CodexUpdate, CodexWindow, CodexWindowName, ReadError, codex_binding,
    publish_codex,
};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;

pub(crate) struct CodexExport {
    directory: PathBuf,
    /// Held from the last permission check until the file is replaced, so a withdrawal is
    /// never overwritten by a reading that started earlier.
    writing: tokio::sync::Mutex<()>,
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Measured([Option<(f64, Option<i64>)>; 2]),
    /// Keeps the last reading of the same login, marked as out of date.
    Stale,
    /// The login is not the opted-in one: earlier numbers must stop being served.
    Unavailable,
}

impl CodexExport {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            writing: tokio::sync::Mutex::new(()),
        }
    }

    /// `None` when the owner has not opted in or the configuration is not valid.
    pub fn binding(&self) -> Option<CodexBinding> {
        codex_binding(&self.directory).ok().flatten()
    }

    pub async fn publish(
        &self,
        binding: CodexBinding,
        reading: &QuotaReading,
        enabled: impl Fn() -> bool,
    ) {
        let observed_at = OffsetDateTime::now_utc();
        let _writing = self.writing.lock().await;
        let outcome = if enabled() {
            outcome(reading, observed_at)
        } else {
            Outcome::Unavailable
        };
        self.write(binding, outcome, observed_at).await;
    }

    pub async fn withdraw(&self) {
        let _writing = self.writing.lock().await;
        if let Some(binding) = self.binding() {
            self.write(binding, Outcome::Unavailable, OffsetDateTime::now_utc())
                .await;
        }
    }

    async fn write(&self, binding: CodexBinding, outcome: Outcome, observed_at: OffsetDateTime) {
        let directory = self.directory.clone();
        // A failed write leaves the previous file, whose own expiry already protects readers.
        let _ = tauri::async_runtime::spawn_blocking(move || {
            write_outcome(&directory, &binding, &outcome, observed_at)
        })
        .await;
    }
}

fn outcome(reading: &QuotaReading, observed_at: OffsetDateTime) -> Outcome {
    match (reading.identity, &reading.value) {
        (Identity::Verified(plan), Some(value)) => {
            match general_windows(value, plan, observed_at.unix_timestamp()) {
                // An answer without any window says nothing new, as in the panel.
                Some([None, None]) => Outcome::Stale,
                Some(windows) => Outcome::Measured(windows.map(|window| {
                    window.map(|window| (window.remaining_percent, window.resets_at))
                })),
                None => Outcome::Unavailable,
            }
        }
        (Identity::Verified(_) | Identity::Unconfirmed, _) => Outcome::Stale,
        (Identity::Refused | Identity::NotRequested, _) => Outcome::Unavailable,
    }
}

fn write_outcome(
    directory: &Path,
    binding: &CodexBinding,
    outcome: &Outcome,
    observed_at: OffsetDateTime,
) -> Result<(), ReadError> {
    let windows: Vec<CodexWindow>;
    let update = match outcome {
        Outcome::Measured(measured) => {
            windows = [CodexWindowName::FiveHours, CodexWindowName::Weekly]
                .into_iter()
                .zip(measured)
                .filter_map(|(name, window)| {
                    let (remaining_percent, resets_at) = (*window)?;
                    Some(CodexWindow {
                        name,
                        remaining_percent,
                        reset_at: resets_at
                            .and_then(|reset| OffsetDateTime::from_unix_timestamp(reset).ok()),
                    })
                })
                .collect();
            CodexUpdate::Measured {
                observed_at,
                windows: &windows,
            }
        }
        Outcome::Stale => CodexUpdate::Stale,
        Outcome::Unavailable => CodexUpdate::Unavailable,
    };
    publish_codex(directory, binding, update, OffsetDateTime::now_utc())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex_projection::PersonalPlan;
    use quotadesk_quota_reader::read_projection;
    use serde_json::{Value, json};
    use tempfile::TempDir;

    // SHA-256 of "<salt>:owner@example.com"; synthetic values.
    const SALT: &str = "0123456789abcdef0123456789abcdef";
    const DIGEST: &str = "d3718dd38536871f8a55d78d5702073ef842d371d76bcc1a5745ae9a47bcd673";

    fn opted_in() -> (TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap().join("quota-reader");
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(
            directory.join("access.json"),
            json!({
                "v": 1, "domain_id": "personal", "environment_id": "pc-01",
                "allowed_routes": ["codex:main"],
                "codex_personal": {"route": "codex:main", "salt": SALT, "email_sha256": DIGEST}
            })
            .to_string(),
        )
        .unwrap();
        (temp, directory)
    }

    fn reply(identity: Identity, now: OffsetDateTime) -> QuotaReading {
        QuotaReading {
            identity,
            value: Some(json!({"id": 3, "result": {"rateLimits": {
                "limitId": "codex", "planType": "pro",
                "primary": {"windowDurationMins": 300, "usedPercent": 100,
                    "resetsAt": now.unix_timestamp() + 3600},
                "secondary": {"windowDurationMins": 10080, "usedPercent": 40,
                    "resetsAt": now.unix_timestamp() + 86400}
            }}})),
        }
    }

    fn publish(directory: &Path, reading: &QuotaReading, now: OffsetDateTime) {
        let binding = CodexExport::new(directory.to_path_buf()).binding().unwrap();
        write_outcome(directory, &binding, &outcome(reading, now), now).unwrap();
    }

    fn read(directory: &Path) -> Value {
        let projection =
            read_projection(directory, "codex:main", OffsetDateTime::now_utc()).unwrap();
        serde_json::to_value(projection).unwrap()["routes"][0].clone()
    }

    fn balances(route: &Value) -> Vec<(String, Option<f64>)> {
        route["limits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|limit| {
                (
                    limit["state"].as_str().unwrap().to_owned(),
                    limit["remaining"].as_f64(),
                )
            })
            .collect()
    }

    #[test]
    fn nothing_is_written_without_an_opt_in() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        let export = CodexExport::new(directory.clone());
        assert!(export.binding().is_none());
        assert_eq!(std::fs::read_dir(directory).unwrap().count(), 0);
        assert!(
            CodexExport::new(temp.path().join("missing"))
                .binding()
                .is_none()
        );
    }

    #[test]
    fn a_verified_reading_reaches_the_agent_with_zero_preserved() {
        let (_temp, directory) = opted_in();
        let now = OffsetDateTime::now_utc();
        publish(
            &directory,
            &reply(Identity::Verified(PersonalPlan::Pro), now),
            now,
        );
        let route = read(&directory);
        assert_eq!(route["state"], "fresh");
        assert_eq!(
            balances(&route),
            [("fresh".into(), Some(0.0)), ("fresh".into(), Some(60.0))]
        );
        for name in ["snapshot.json", "access.json"] {
            let file = std::fs::read_to_string(directory.join(name)).unwrap();
            assert!(!file.contains("owner@example.com"), "{name}");
        }
    }

    #[test]
    fn a_failed_or_unconfirmed_reading_keeps_the_last_balance_as_stale() {
        let now = OffsetDateTime::now_utc();
        let unconfirmed = reply(Identity::Unconfirmed, now);
        for failure in [&QuotaReading::new(true), &unconfirmed] {
            let (_temp, directory) = opted_in();
            publish(
                &directory,
                &reply(Identity::Verified(PersonalPlan::Pro), now),
                now,
            );
            publish(&directory, failure, now);
            let route = read(&directory);
            assert_ne!(route["state"], "fresh");
            assert_eq!(
                balances(&route),
                [("stale".into(), Some(0.0)), ("stale".into(), Some(60.0))]
            );
        }
    }

    #[test]
    fn another_login_removes_the_previous_balance() {
        let (_temp, directory) = opted_in();
        let now = OffsetDateTime::now_utc();
        publish(
            &directory,
            &reply(Identity::Verified(PersonalPlan::Pro), now),
            now,
        );
        publish(&directory, &reply(Identity::Refused, now), now);
        let route = read(&directory);
        assert_eq!(route["state"], "unavailable");
        assert!(balances(&route).iter().all(|(_, value)| value.is_none()));
    }

    #[test]
    fn a_refused_login_removes_the_balance_even_when_its_reading_failed() {
        let (_temp, directory) = opted_in();
        let now = OffsetDateTime::now_utc();
        publish(
            &directory,
            &reply(Identity::Verified(PersonalPlan::Pro), now),
            now,
        );
        let refused = QuotaReading {
            value: None,
            identity: Identity::Refused,
        };
        publish(&directory, &refused, now);
        assert_eq!(read(&directory)["state"], "unavailable");
    }

    #[test]
    fn an_empty_answer_keeps_the_last_balance_as_stale() {
        let now = OffsetDateTime::now_utc();
        for value in [
            json!({"id": 3, "result": null}),
            json!({"id": 3, "result": {}}),
        ] {
            let reading = QuotaReading {
                value: Some(value),
                identity: Identity::Verified(PersonalPlan::Pro),
            };
            assert_eq!(outcome(&reading, now), Outcome::Stale);
        }
    }

    #[test]
    fn limits_of_another_plan_are_never_attributed_to_the_confirmed_one() {
        let now = OffsetDateTime::now_utc();
        let reading = reply(Identity::Verified(PersonalPlan::Plus), now);
        assert_eq!(outcome(&reading, now), Outcome::Unavailable);
    }

    #[test]
    fn turning_the_connection_off_wins_over_a_reading_in_flight() {
        let (_temp, directory) = opted_in();
        let export = CodexExport::new(directory.clone());
        let now = OffsetDateTime::now_utc();
        let verified = reply(Identity::Verified(PersonalPlan::Pro), now);
        let publish = |enabled: bool| {
            tauri::async_runtime::block_on(export.publish(
                export.binding().unwrap(),
                &verified,
                move || enabled,
            ));
            read(&directory)["state"].clone()
        };
        assert_eq!(publish(true), "fresh");
        tauri::async_runtime::block_on(export.withdraw());
        assert_eq!(read(&directory)["state"], "unavailable");
        assert_eq!(publish(false), "unavailable");
    }
}
