use crate::codex::QuotaSnapshot;
use crate::connections::LocalDatabase;
use rusqlite::params;
use serde::Serialize;

const MIN_RECORD_INTERVAL_SECS: i64 = 5 * 60;
const MAX_HISTORY_DAYS: i64 = 90;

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

pub fn record_snapshot(
    db: &LocalDatabase,
    provider_id: &str,
    connection_id: Option<&str>,
    snapshot: &QuotaSnapshot,
) {
    if snapshot.windows.is_empty() {
        return;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let conn = db.lock();
    let tx = match conn.unchecked_transaction() {
        Ok(tx) => tx,
        Err(_) => return,
    };
    for window in &snapshot.windows {
        let label = window.label.trim();
        if label.is_empty() {
            continue;
        }
        let group = window.group.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let amount = window.amount.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let stale = snapshot.stale || snapshot.error.is_some();
        let should_record: bool = tx
            .query_row(
                "SELECT ts, used_percent, amount, stale FROM usage_history
                 WHERE provider_id = ?1
                   AND ((connection_id IS NULL AND ?2 IS NULL) OR connection_id = ?2)
                   AND window_label = ?3
                   AND ((window_group IS NULL AND ?4 IS NULL) OR window_group = ?4)
                 ORDER BY ts DESC LIMIT 1",
                params![provider_id, connection_id, label, group],
                |row| {
                    let last_ts: i64 = row.get(0)?;
                    let last_pct: f64 = row.get(1)?;
                    let last_amount: Option<String> = row.get(2)?;
                    let last_stale: i64 = row.get(3)?;
                    let unchanged = (last_pct - window.used_percent).abs() < 0.01
                        && last_amount.as_deref() == amount
                        && (last_stale != 0) == stale;
                    let too_soon = now - last_ts < MIN_RECORD_INTERVAL_SECS;
                    Ok(!(unchanged && too_soon))
                },
            )
            .unwrap_or(true);
        if !should_record {
            continue;
        }
        let _ = tx.execute(
            "INSERT INTO usage_history
             (ts, provider_id, connection_id, window_label, window_group, used_percent, amount, resets_at, stale)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                now,
                provider_id,
                connection_id,
                label,
                group,
                window.used_percent,
                amount,
                window.resets_at,
                if stale { 1i64 } else { 0i64 },
            ],
        );
    }
    let cutoff = now - MAX_HISTORY_DAYS * 24 * 60 * 60;
    let _ = tx.execute("DELETE FROM usage_history WHERE ts < ?1", params![cutoff]);
    let _ = tx.commit();
}

pub fn query_history(
    db: &LocalDatabase,
    provider_id: &str,
    since_ts: i64,
    limit: usize,
) -> Result<Vec<UsageHistoryPoint>, String> {
    let conn = db.lock();
    let mut stmt = conn
        .prepare(
            "SELECT ts, provider_id, connection_id, window_label, window_group, used_percent, amount, resets_at, stale
             FROM usage_history
             WHERE provider_id = ?1 AND ts >= ?2
             ORDER BY ts ASC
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
    let mut out = Vec::new();
    for r in rows {
        if let Ok(p) = r { out.push(p); }
    }
    Ok(out)
}
