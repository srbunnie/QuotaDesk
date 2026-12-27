use quotadesk_quota_reader::{Snapshot, publish_snapshot, read_projection};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};
use tempfile::{TempDir, tempdir};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

struct Fixture {
    _temp: TempDir,
    root: PathBuf,
    profile: PathBuf,
    now: OffsetDateTime,
}

fn iso(value: OffsetDateTime) -> String {
    value.format(&Rfc3339).unwrap()
}

impl Fixture {
    fn new() -> Self {
        let temp = tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let base = if cfg!(target_os = "macos") {
            root.join("Library/Application Support")
        } else {
            root.clone()
        };
        let profile = base
            .join("com.quotadesk.opensource.dev")
            .join("quota-reader");
        fs::create_dir_all(&profile).unwrap();
        let fixture = Self {
            _temp: temp,
            root,
            profile,
            now: OffsetDateTime::now_utc(),
        };
        fixture.write(
            "access.json",
            &json!({
                "v": 1, "domain_id": "personal", "environment_id": "pc-01",
                "allowed_routes": ["codex:fixture"],
            }),
        );
        fixture
    }

    fn write(&self, name: &str, value: &Value) {
        fs::write(self.profile.join(name), serde_json::to_vec(value).unwrap()).unwrap();
    }

    fn snapshot(&self) -> Value {
        let observed = iso(self.now - Duration::seconds(10));
        let expires = iso(self.now + Duration::minutes(5));
        let reset = iso(self.now + Duration::hours(1));
        json!({
            "v": 1, "domain_id": "personal", "environment_id": "pc-01",
            "generated_at": observed,
            "routes": [
                {"id": "codex:fixture", "billing": "subscription", "limits": [
                    {"limit_id": "l1", "cycle_id": "c1", "window": "5h", "unit": "percent",
                     "state": "fresh", "remaining": 0, "source": "fixture",
                     "observed_at": observed, "expires_at": expires, "reset_at": reset},
                    {"limit_id": "l2", "cycle_id": "c2", "window": "7d", "unit": "percent",
                     "state": "fresh", "remaining": 80, "source": "fixture",
                     "observed_at": observed, "expires_at": expires, "reset_at": reset}
                ]},
                {"id": "claude:private", "billing": "subscription", "limits": []}
            ]
        })
    }

    fn query(&self, allow: &str) -> (i32, Value) {
        let output = Command::new(env!("CARGO_BIN_EXE_quotadesk-cli"))
            .env("LOCALAPPDATA", &self.root)
            .env("HOME", &self.root)
            .env("XDG_DATA_HOME", &self.root)
            .env("PATH", &self.root)
            .args(["quota", "--allow", allow, "--json"])
            .output()
            .unwrap();
        assert!(output.stderr.is_empty());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            stdout.lines().count(),
            1,
            "expected one JSON line: {stdout:?}"
        );
        (
            output.status.code().unwrap(),
            serde_json::from_str(&stdout).unwrap(),
        )
    }
}

#[test]
fn zero_is_fresh_and_only_the_authorized_route_is_returned() {
    let fixture = Fixture::new();
    fixture.write("snapshot.json", &fixture.snapshot());
    let (code, result) = fixture.query("codex:fixture");
    assert_eq!(code, 0);
    assert_eq!(result["dispatch_authorized"], false);
    assert_eq!(result["routes"].as_array().unwrap().len(), 1);
    assert_eq!(result["routes"][0]["state"], "fresh");
    assert_eq!(
        result["routes"][0]["limits"][0]["remaining"].as_f64(),
        Some(0.0)
    );
}

#[test]
fn reset_and_missing_window_are_partial_or_unusable_without_guessing_a_balance() {
    let fixture = Fixture::new();
    let mut snapshot = fixture.snapshot();
    snapshot["routes"][0]["limits"][1]["state"] = json!("unknown");
    snapshot["routes"][0]["limits"][1]["remaining"] = Value::Null;
    fixture.write("snapshot.json", &snapshot);
    let (code, result) = fixture.query("codex:fixture");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["state"], "partial");
    assert!(result["routes"][0]["limits"][1]["remaining"].is_null());

    snapshot["routes"][0]["limits"][0]["reset_at"] = json!(iso(fixture.now - Duration::seconds(1)));
    fixture.write("snapshot.json", &snapshot);
    let (code, result) = fixture.query("codex:fixture");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["limits"][0]["state"], "stale");
    assert_eq!(
        result["routes"][0]["limits"][0]["remaining"].as_f64(),
        Some(0.0)
    );
}

#[test]
fn a_mixed_scope_request_is_denied_without_returning_any_routes() {
    let fixture = Fixture::new();
    fs::write(fixture.profile.join("snapshot.json"), b"{").unwrap();
    let (code, result) = fixture.query("codex:fixture,claude:private");
    assert_eq!(code, 3);
    assert_eq!(result, json!({"v": 1, "error": "scope_denied"}));
}

#[test]
fn expired_measurement_and_non_applicable_window_have_distinct_states() {
    let fixture = Fixture::new();
    let mut snapshot = fixture.snapshot();
    snapshot["routes"][0]["limits"][1] = json!({
        "limit_id": "l2", "window": "7d", "unit": "percent",
        "state": "not_applicable", "source": "fixture",
    });
    fixture.write("snapshot.json", &snapshot);
    assert_eq!(fixture.query("codex:fixture").0, 0);

    snapshot["routes"][0]["limits"][0]["expires_at"] =
        json!(iso(fixture.now - Duration::seconds(1)));
    fixture.write("snapshot.json", &snapshot);
    let (code, result) = fixture.query("codex:fixture");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["limits"][0]["state"], "stale");
    assert_eq!(result["routes"][0]["limits"][1]["state"], "not_applicable");
}

#[test]
fn shared_limits_must_agree_and_unknown_schema_is_rejected() {
    let fixture = Fixture::new();
    let mut snapshot = fixture.snapshot();
    snapshot["routes"][1]["limits"] = json!([snapshot["routes"][0]["limits"][0]]);
    fixture.write("snapshot.json", &snapshot);
    assert_eq!(fixture.query("codex:fixture").0, 0);

    snapshot["routes"][1]["limits"][0]["remaining"] = json!(20);
    fixture.write("snapshot.json", &snapshot);
    assert_eq!(fixture.query("codex:fixture").0, 5);

    snapshot["routes"][1]["limits"][0]["remaining"] = json!(0);
    snapshot["v"] = json!(2);
    fixture.write("snapshot.json", &snapshot);
    assert_eq!(fixture.query("codex:fixture").0, 5);
}

#[test]
fn invalid_clock_profile_and_partial_file_fail_closed() {
    let fixture = Fixture::new();
    let mut snapshot = fixture.snapshot();
    snapshot["routes"][0]["limits"][0]["observed_at"] =
        json!(iso(fixture.now + Duration::minutes(1)));
    fixture.write("snapshot.json", &snapshot);
    assert_eq!(fixture.query("codex:fixture").0, 5);

    snapshot = fixture.snapshot();
    snapshot["environment_id"] = json!("pc-02");
    fixture.write("snapshot.json", &snapshot);
    assert_eq!(fixture.query("codex:fixture").0, 3);

    fs::write(fixture.profile.join("snapshot.json"), b"{").unwrap();
    assert_eq!(fixture.query("codex:fixture").0, 5);
}

#[test]
fn a_measurement_with_a_reset_before_observation_is_rejected() {
    let fixture = Fixture::new();
    let mut snapshot = fixture.snapshot();
    snapshot["routes"][0]["limits"][0]["reset_at"] =
        json!(iso(fixture.now - Duration::seconds(11)));
    fixture.write("snapshot.json", &snapshot);
    let (code, result) = fixture.query("codex:fixture");
    assert_eq!(code, 5);
    assert_eq!(result, json!({"v": 1, "error": "invalid_snapshot"}));
}

#[test]
fn oversize_and_non_regular_entries_are_rejected() {
    let fixture = Fixture::new();
    let path = fixture.profile.join("snapshot.json");
    fs::write(&path, vec![b' '; 256 * 1024 + 1]).unwrap();
    assert_eq!(fixture.query("codex:fixture").0, 5);

    fs::remove_file(&path).unwrap();
    fs::create_dir(path).unwrap();
    assert_eq!(fixture.query("codex:fixture").0, 5);
}

#[test]
fn publisher_filters_scope_and_keeps_the_last_file_when_identity_changes() {
    let fixture = Fixture::new();
    let snapshot: Snapshot = serde_json::from_value(fixture.snapshot()).unwrap();
    publish_snapshot(&fixture.profile, snapshot, fixture.now).unwrap();
    let path = fixture.profile.join("snapshot.json");
    let original = fs::read(&path).unwrap();
    let data: Value = serde_json::from_slice(&original).unwrap();
    assert_eq!(data["routes"].as_array().unwrap().len(), 1);
    assert_eq!(data["routes"][0]["id"], "codex:fixture");

    let mut wrong_profile = fixture.snapshot();
    wrong_profile["environment_id"] = json!("pc-02");
    let snapshot = serde_json::from_value(wrong_profile).unwrap();
    assert!(publish_snapshot(&fixture.profile, snapshot, fixture.now).is_err());
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn concurrent_readers_observe_complete_files_when_a_snapshot_is_replaced() {
    let fixture = Fixture::new();
    let snapshot = serde_json::from_value(fixture.snapshot()).unwrap();
    publish_snapshot(&fixture.profile, snapshot, fixture.now).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for index in 0..16 {
                let mut sample = fixture.snapshot();
                sample["routes"][0]["limits"][0]["remaining"] = json!(index % 2);
                let snapshot = serde_json::from_value(sample).unwrap();
                publish_snapshot(&fixture.profile, snapshot, fixture.now).unwrap();
            }
        });
        for _ in 0..128 {
            let current = read_projection(&fixture.profile, "codex:fixture", fixture.now).unwrap();
            assert_eq!(current.exit_code(), 0);
            let current = serde_json::to_value(current).unwrap();
            assert!(matches!(
                current["routes"][0]["limits"][0]["remaining"].as_f64(),
                Some(0.0) | Some(1.0)
            ));
        }
    });
}
