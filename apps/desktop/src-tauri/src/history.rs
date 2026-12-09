use crate::codex::QuotaSnapshot;
use crate::connections::LocalDatabase;
use rusqlite::{Connection, params};
use serde::Serialize;

/// Minimum spacing between two identical readings of the same window.
const MIN_RECORD_INTERVAL_SECS: i64 = 5 * 60;
const MAX_HISTORY_DAYS: i64 = 90;
const MAX_HISTORY_SECS: i64 = MAX_HISTORY_DAYS * 24 * 60 * 60;
/// Retention only needs to run now and then; the cutoff moves by seconds per call.
const PRUNE_EVERY_SECS: i64 = 60 * 60;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageHistoryPoint {
    pub ts: i64,
    pub provider_id: String,
    pub connection_id: Option<String>,
    pub window_label: String,
    pub window_group: Option<String>,
    pub used_percent: f64,
    pub amount: Option<String>,
    pub resets_at: Option<i64>,
    pub stale: bool,
}

struct LastReading {
    ts: i64,
    used_percent: f64,
    amount: Option<String>,
}

/// Decides whether a reading adds information to the history.
/// The same reading (same or older timestamp) is never stored twice, and an
/// unchanged value is stored again only after the throttle interval.
fn should_record(
    last: Option<&LastReading>,
    ts: i64,
    used_percent: f64,
    amount: Option<&str>,
) -> bool {
    let Some(last) = last else { return true };
    if ts <= last.ts {
        return false;
    }
    let unchanged =
        (last.used_percent - used_percent).abs() < 0.01 && last.amount.as_deref() == amount;
    !(unchanged && ts - last.ts < MIN_RECORD_INTERVAL_SECS)
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// Stores a snapshot from a background thread so the quota command that
/// produced it never waits on (or fails because of) the history table.
pub fn record_snapshot_in_background(
    db: &LocalDatabase,
    provider_id: &str,
    connection_id: Option<&str>,
    snapshot: &QuotaSnapshot,
) {
    // Stale or failed reads are not new information: recording them would
    // draw a flat line that looks like fresh data.
    if snapshot.stale || snapshot.error.is_some() || snapshot.windows.is_empty() {
        return;
    }
    let db = db.clone();
    let provider_id = provider_id.to_owned();
    let connection_id = connection_id.map(str::to_owned);
    let snapshot = snapshot.clone();
    tauri::async_runtime::spawn_blocking(move || {
        record_snapshot(&db, &provider_id, connection_id.as_deref(), &snapshot);
    });
}

pub fn record_snapshot(
    db: &LocalDatabase,
    provider_id: &str,
    connection_id: Option<&str>,
    snapshot: &QuotaSnapshot,
) {
    let conn = db.lock();
    // History is best effort; a failure here must never reach the user.
    let _ = record_snapshot_on(&conn, provider_id, connection_id, snapshot, unix_now());
}

fn record_snapshot_on(
    conn: &Connection,
    provider_id: &str,
    connection_id: Option<&str>,
    snapshot: &QuotaSnapshot,
    now: i64,
) -> rusqlite::Result<()> {
    if snapshot.stale || snapshot.error.is_some() || snapshot.windows.is_empty() {
        return Ok(());
    }
    // Timestamp of the reading itself when the provider reports it, so a cached
    // reading served again keeps its original time instead of looking new.
    let ts = snapshot.checked_at.map_or(now, |checked| checked.min(now));
    let tx = conn.unchecked_transaction()?;
    for window in &snapshot.windows {
        let label = window.label.trim();
        if label.is_empty() || !window.used_percent.is_finite() {
            continue;
        }
        let group = window
            .group
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let amount = window
            .amount
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let last = tx
            .query_row(
                "SELECT ts, used_percent, amount FROM usage_history
                 WHERE provider_id = ?1
                   AND connection_id IS ?2
                   AND window_label = ?3
                   AND window_group IS ?4
                 ORDER BY ts DESC LIMIT 1",
                params![provider_id, connection_id, label, group],
                |row| {
                    Ok(LastReading {
                        ts: row.get(0)?,
                        used_percent: row.get(1)?,
                        amount: row.get(2)?,
                    })
                },
            )
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                other => Err(other),
            })?;
        if !should_record(last.as_ref(), ts, window.used_percent, amount) {
            continue;
        }
        tx.execute(
            "INSERT INTO usage_history
             (ts, provider_id, connection_id, window_label, window_group, used_percent, amount, resets_at, stale)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
            params![
                ts,
                provider_id,
                connection_id,
                label,
                group,
                window.used_percent,
                amount,
                window.resets_at,
            ],
        )?;
    }
    prune_if_due(&tx, now)?;
    tx.commit()
}

/// Deletes rows older than the retention window, at most once per hour.
fn prune_if_due(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    let last_prune: Option<i64> = conn
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM app_metadata WHERE key = 'usage_history_pruned_at'",
            [],
            |row| row.get(0),
        )
        .ok();
    if last_prune.is_some_and(|at| now - at < PRUNE_EVERY_SECS && at <= now) {
        return Ok(());
    }
    conn.execute(
        "DELETE FROM usage_history WHERE ts < ?1",
        params![now - MAX_HISTORY_SECS],
    )?;
    conn.execute(
        "INSERT INTO app_metadata (key, value) VALUES ('usage_history_pruned_at', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![now.to_string()],
    )?;
    Ok(())
}

pub fn query_history(
    db: &LocalDatabase,
    provider_id: &str,
    since_ts: i64,
    limit: usize,
) -> Result<Vec<UsageHistoryPoint>, String> {
    let conn = db.lock();
    query_history_on(&conn, provider_id, since_ts, limit)
}

fn query_history_on(
    conn: &Connection,
    provider_id: &str,
    since_ts: i64,
    limit: usize,
) -> Result<Vec<UsageHistoryPoint>, String> {
    // Newest rows first so the limit trims the oldest points, then flipped to
    // chronological order for drawing.
    let mut stmt = conn
        .prepare(
            "SELECT ts, provider_id, connection_id, window_label, window_group, used_percent, amount, resets_at, stale
             FROM usage_history
             WHERE provider_id = ?1 AND ts >= ?2
             ORDER BY ts DESC, id DESC
             LIMIT ?3",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![provider_id, since_ts, limit as i64], |row| {
            Ok(UsageHistoryPoint {
                ts: row.get(0)?,
                provider_id: row.get(1)?,
                connection_id: row.get(2)?,
                window_label: row.get(3)?,
                window_group: row.get(4)?,
                used_percent: row.get(5)?,
                amount: row.get(6)?,
                resets_at: row.get(7)?,
                stale: row.get::<_, i64>(8)? != 0,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    out.reverse();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex::QuotaWindow;
    use crate::credential_store::TestXorSecretStore;
    use std::sync::Arc;

    fn test_db() -> LocalDatabase {
        let folder = std::env::temp_dir().join(format!(
            "quotadesk-history-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!(
            "history-{}.sqlite3",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        LocalDatabase::open_with_store(path, Arc::new(TestXorSecretStore)).unwrap()
    }

    fn window(label: &str, used_percent: f64) -> QuotaWindow {
        QuotaWindow {
            label: label.into(),
            group: None,
            amount: None,
            used_percent,
            resets_at: None,
        }
    }

    fn snapshot(windows: Vec<QuotaWindow>, checked_at: i64) -> QuotaSnapshot {
        QuotaSnapshot {
            windows,
            checked_at: Some(checked_at),
            ..QuotaSnapshot::default()
        }
    }

    fn count(conn: &Connection) -> i64 {
        conn.query_row("SELECT COUNT(*) FROM usage_history", [], |r| r.get(0))
            .unwrap()
    }

    const T0: i64 = 1_800_000_000;

    #[test]
    fn throttles_unchanged_values_but_records_changes_immediately() {
        let db = test_db();
        let conn = db.lock();
        let rec = |pct: f64, at: i64| {
            record_snapshot_on(
                &conn,
                "codex",
                None,
                &snapshot(vec![window("5 horas", pct)], at),
                at,
            )
            .unwrap();
        };
        rec(10.0, T0);
        rec(10.0, T0 + 60); // unchanged, inside 5 minutes: skipped
        assert_eq!(count(&conn), 1);
        rec(12.0, T0 + 90); // changed: recorded right away
        assert_eq!(count(&conn), 2);
        rec(12.0, T0 + 90 + MIN_RECORD_INTERVAL_SECS - 1); // still inside the interval
        assert_eq!(count(&conn), 2);
        rec(12.0, T0 + 90 + MIN_RECORD_INTERVAL_SECS); // interval elapsed: heartbeat
        assert_eq!(count(&conn), 3);
    }

    #[test]
    fn never_records_the_same_reading_twice_and_keeps_windows_separate() {
        let db = test_db();
        let conn = db.lock();
        let snap = snapshot(vec![window("5 horas", 10.0), window("Semanal", 40.0)], T0);
        record_snapshot_on(&conn, "codex", None, &snap, T0 + 1).unwrap();
        record_snapshot_on(&conn, "codex", None, &snap, T0 + 1000).unwrap();
        assert_eq!(count(&conn), 2); // one row per window, cached reading not repeated
        let ts: i64 = conn
            .query_row("SELECT MAX(ts) FROM usage_history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ts, T0); // the reading's own time, not the moment it was served
    }

    #[test]
    fn skips_stale_failed_and_empty_snapshots() {
        let db = test_db();
        let conn = db.lock();
        let mut stale = snapshot(vec![window("5 horas", 10.0)], T0);
        stale.stale = true;
        let mut failed = snapshot(vec![window("5 horas", 10.0)], T0);
        failed.error = Some("falhou".into());
        let empty = snapshot(vec![], T0);
        for s in [&stale, &failed, &empty] {
            record_snapshot_on(&conn, "codex", None, s, T0).unwrap();
        }
        let nan = snapshot(vec![window("5 horas", f64::NAN)], T0);
        record_snapshot_on(&conn, "codex", None, &nan, T0).unwrap();
        assert_eq!(count(&conn), 0);
    }

    #[test]
    fn separates_connections_and_groups_with_null_safe_matching() {
        let db = test_db();
        let conn = db.lock();
        let mut grouped = window("Semanal", 20.0);
        grouped.group = Some("Modelo A".into());
        let snap = snapshot(vec![window("Semanal", 20.0), grouped], T0);
        record_snapshot_on(&conn, "claude", None, &snap, T0).unwrap();
        record_snapshot_on(&conn, "claude", Some("conn-a"), &snap, T0).unwrap();
        assert_eq!(count(&conn), 4);
        // Same data later and unchanged: all four series are throttled independently.
        record_snapshot_on(
            &conn,
            "claude",
            None,
            &snapshot(snap.windows.clone(), T0 + 30),
            T0 + 30,
        )
        .unwrap();
        record_snapshot_on(
            &conn,
            "claude",
            Some("conn-a"),
            &snapshot(snap.windows.clone(), T0 + 30),
            T0 + 30,
        )
        .unwrap();
        assert_eq!(count(&conn), 4);
    }

    #[test]
    fn retention_removes_rows_older_than_90_days_at_most_hourly() {
        let db = test_db();
        let conn = db.lock();
        let now = T0 + 200 * 24 * 3600;
        for (ts, label) in [
            (now - MAX_HISTORY_SECS - 10, "antigo"),
            (now - MAX_HISTORY_SECS + 10, "dentro"),
        ] {
            conn.execute(
                "INSERT INTO usage_history (ts, provider_id, window_label, used_percent) VALUES (?1, 'codex', ?2, 1.0)",
                params![ts, label],
            )
            .unwrap();
        }
        record_snapshot_on(
            &conn,
            "codex",
            None,
            &snapshot(vec![window("5 horas", 5.0)], now),
            now,
        )
        .unwrap();
        let labels: Vec<String> = conn
            .prepare("SELECT window_label FROM usage_history ORDER BY ts")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(labels, vec!["dentro", "5 horas"]);

        // A row that ages out within the hour waits for the next prune.
        conn.execute(
            "INSERT INTO usage_history (ts, provider_id, window_label, used_percent) VALUES (?1, 'codex', 'velho', 1.0)",
            params![now - MAX_HISTORY_SECS - 5],
        )
        .unwrap();
        record_snapshot_on(
            &conn,
            "codex",
            None,
            &snapshot(vec![window("5 horas", 6.0)], now + 60),
            now + 60,
        )
        .unwrap();
        assert_eq!(count(&conn), 4);
        record_snapshot_on(
            &conn,
            "codex",
            None,
            &snapshot(vec![window("5 horas", 7.0)], now + PRUNE_EVERY_SECS),
            now + PRUNE_EVERY_SECS,
        )
        .unwrap();
        let old: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM usage_history WHERE window_label IN ('velho','antigo')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(old, 0);
    }

    #[test]
    fn query_returns_chronological_points_and_trims_the_oldest_on_limit() {
        let db = test_db();
        let conn = db.lock();
        for i in 0..10 {
            record_snapshot_on(
                &conn,
                "codex",
                None,
                &snapshot(vec![window("5 horas", i as f64)], T0 + i * 600),
                T0 + i * 600,
            )
            .unwrap();
        }
        record_snapshot_on(
            &conn,
            "cursor",
            None,
            &snapshot(vec![window("Mensal", 1.0)], T0),
            T0,
        )
        .unwrap();
        let points = query_history_on(&conn, "codex", T0 + 600, 4).unwrap();
        let pcts: Vec<f64> = points.iter().map(|p| p.used_percent).collect();
        assert_eq!(pcts, vec![6.0, 7.0, 8.0, 9.0]); // newest four, oldest first
        assert!(points.iter().all(|p| p.provider_id == "codex" && !p.stale));
        assert_eq!(
            query_history_on(&conn, "codex", T0 + 100_000, 10)
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn keeps_amount_text_and_treats_absent_amount_as_null() {
        let db = test_db();
        let conn = db.lock();
        let mut with_amount = window("Saldo", 30.0);
        with_amount.amount = Some(" US$ 7,00 de US$ 10,00 ".into());
        record_snapshot_on(
            &conn,
            "openrouter",
            None,
            &snapshot(vec![with_amount, window("Sem valor", 5.0)], T0),
            T0,
        )
        .unwrap();
        let points = query_history_on(&conn, "openrouter", 0, 10).unwrap();
        let by_label = |l: &str| points.iter().find(|p| p.window_label == l).unwrap();
        assert_eq!(
            by_label("Saldo").amount.as_deref(),
            Some("US$ 7,00 de US$ 10,00")
        );
        assert_eq!(by_label("Sem valor").amount, None);
    }

    #[test]
    fn should_record_rules() {
        let last = LastReading {
            ts: 1000,
            used_percent: 10.0,
            amount: None,
        };
        assert!(should_record(None, 1, 5.0, None));
        assert!(!should_record(Some(&last), 1000, 50.0, None)); // same timestamp
        assert!(!should_record(Some(&last), 900, 50.0, None)); // older reading
        assert!(should_record(Some(&last), 1001, 10.5, None)); // changed
        assert!(should_record(Some(&last), 1001, 10.0, Some("US$ 1"))); // amount changed
        assert!(!should_record(Some(&last), 1001, 10.005, None)); // below tolerance
    }
}
