use quotadesk_quota_reader::{
    CodexUpdate, CodexWindow, CodexWindowName, ReadError, Snapshot, codex_binding, publish_codex,
    publish_snapshot, read_projection,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, process::Command};
use tempfile::{TempDir, tempdir};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

const SALT_A: &str = "0123456789abcdef0123456789abcdef";
const SALT_B: &str = "fedcba9876543210fedcba9876543210";
const EMAIL_A: &str = "synthetic-owner-a@example.com";
const EMAIL_B: &str = "synthetic-owner-b@example.com";

fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        write!(&mut out, "{byte:02x}").unwrap();
    }
    out
}

fn email_hash(salt: &str, email: &str) -> String {
    sha256_hex(&format!(
        "{}:{}",
        salt.to_ascii_lowercase(),
        email.trim().to_ascii_lowercase()
    ))
}

fn iso(value: OffsetDateTime) -> String {
    value.format(&Rfc3339).unwrap()
}

struct Fixture {
    _temp: TempDir,
    root: PathBuf,
    profile: PathBuf,
    now: OffsetDateTime,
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
        let now = OffsetDateTime::now_utc();
        // Truncate sub-nanosecond precision consistency with RFC3339 roundtrip
        let fixture = Self {
            _temp: temp,
            root,
            profile,
            now,
        };
        fixture.write_access_codex("codex:personal", SALT_A, &email_hash(SALT_A, EMAIL_A));
        fixture
    }

    fn write(&self, name: &str, value: &Value) {
        fs::write(self.profile.join(name), serde_json::to_vec(value).unwrap()).unwrap();
    }

    fn write_access(&self, value: &Value) {
        self.write("access.json", value);
    }

    fn write_access_codex(&self, route: &str, salt: &str, digest: &str) {
        self.write_access(&json!({
            "v": 1,
            "domain_id": "personal",
            "environment_id": "pc-01",
            "allowed_routes": [route],
            "codex_personal": {
                "route": route,
                "salt": salt,
                "email_sha256": digest
            }
        }));
    }

    fn read_snapshot_raw(&self) -> String {
        fs::read_to_string(self.profile.join("snapshot.json")).unwrap()
    }

    fn read_snapshot_json(&self) -> Value {
        serde_json::from_str(&self.read_snapshot_raw()).unwrap()
    }

    fn query(&self, allow: &str) -> (i32, Value, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_quotadesk-cli"))
            .env("LOCALAPPDATA", &self.root)
            .env("HOME", &self.root)
            .env("XDG_DATA_HOME", &self.root)
            .env("PATH", &self.root)
            .args(["quota", "--allow", allow, "--json"])
            .output()
            .unwrap();
        assert!(
            output.stderr.is_empty(),
            "unexpected stderr: {:?}",
            output.stderr
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            stdout.lines().count(),
            1,
            "expected one JSON line: {stdout:?}"
        );
        let parsed: Value = serde_json::from_str(&stdout).unwrap();
        (output.status.code().unwrap(), parsed, stdout)
    }
}

#[test]
fn codex_binding_is_optional_and_validates_opt_in_rules() {
    let fixture = Fixture::new();

    // Absent codex_personal remains valid v1 and returns None
    fixture.write_access(&json!({
        "v": 1,
        "domain_id": "personal",
        "environment_id": "pc-01",
        "allowed_routes": ["codex:personal"]
    }));
    assert!(codex_binding(&fixture.profile).unwrap().is_none());

    // Valid codex_personal with uppercase hex salt/digest still matches normalized email
    let digest_upper = email_hash(SALT_A, EMAIL_A).to_ascii_uppercase();
    fixture.write_access_codex(
        "codex:personal",
        &SALT_A.to_ascii_uppercase(),
        &digest_upper,
    );
    let binding = codex_binding(&fixture.profile).unwrap().unwrap();
    assert!(binding.matches_email(EMAIL_A));
    assert!(binding.matches_email("  SYNTHETIC-OWNER-A@Example.COM \t\r\n"));
    assert!(!binding.matches_email(EMAIL_B));
    assert!(!binding.matches_email(""));
    assert!(!binding.matches_email("   "));
    assert!(!binding.matches_email("synthetic-owner-a @example.com"));

    // Debug representation must never leak salt, digest, or email
    let debug = format!("{binding:?}");
    assert!(!debug.contains(SALT_A));
    assert!(!debug.contains(&email_hash(SALT_A, EMAIL_A)));
    assert!(!debug.contains(EMAIL_A));

    // Group alias is rejected
    fixture.write_access(&json!({
        "v": 1,
        "domain_id": "personal",
        "environment_id": "pc-01",
        "allowed_routes": ["codex:personal/group"],
        "codex_personal": {
            "route": "codex:personal/group",
            "salt": SALT_A,
            "email_sha256": email_hash(SALT_A, EMAIL_A)
        }
    }));
    assert!(matches!(
        codex_binding(&fixture.profile),
        Err(ReadError::ScopeDenied)
    ));

    // Non-codex provider is rejected
    fixture.write_access(&json!({
        "v": 1,
        "domain_id": "personal",
        "environment_id": "pc-01",
        "allowed_routes": ["claude:personal"],
        "codex_personal": {
            "route": "claude:personal",
            "salt": SALT_A,
            "email_sha256": email_hash(SALT_A, EMAIL_A)
        }
    }));
    assert!(matches!(
        codex_binding(&fixture.profile),
        Err(ReadError::ScopeDenied)
    ));

    // Route not listed in allowed_routes is rejected
    fixture.write_access(&json!({
        "v": 1,
        "domain_id": "personal",
        "environment_id": "pc-01",
        "allowed_routes": ["claude:other"],
        "codex_personal": {
            "route": "codex:personal",
            "salt": SALT_A,
            "email_sha256": email_hash(SALT_A, EMAIL_A)
        }
    }));
    assert!(matches!(
        codex_binding(&fixture.profile),
        Err(ReadError::ScopeDenied)
    ));

    // Salt shorter than 32 hex chars or non-hex is rejected
    fixture.write_access_codex(
        "codex:personal",
        &SALT_A[..31],
        &email_hash(SALT_A, EMAIL_A),
    );
    assert!(matches!(
        codex_binding(&fixture.profile),
        Err(ReadError::InvalidSnapshot)
    ));
    fixture.write_access_codex(
        "codex:personal",
        "0123456789abcdef0123456789abcdeg",
        &email_hash(SALT_A, EMAIL_A),
    );
    assert!(matches!(
        codex_binding(&fixture.profile),
        Err(ReadError::InvalidSnapshot)
    ));

    // Digest wrong length or non-hex is rejected
    fixture.write_access_codex("codex:personal", SALT_A, &email_hash(SALT_A, EMAIL_A)[..63]);
    assert!(matches!(
        codex_binding(&fixture.profile),
        Err(ReadError::InvalidSnapshot)
    ));
    fixture.write_access_codex(
        "codex:personal",
        SALT_A,
        &format!("{}z", &email_hash(SALT_A, EMAIL_A)[..63]),
    );
    assert!(matches!(
        codex_binding(&fixture.profile),
        Err(ReadError::InvalidSnapshot)
    ));
}

#[test]
fn publish_codex_preserves_zero_ttl_reset_and_hides_binding_from_cli() {
    let fixture = Fixture::new();
    let binding = codex_binding(&fixture.profile).unwrap().unwrap();
    let observed = fixture.now - Duration::seconds(15);
    let reset_5h = observed + Duration::hours(2);
    let invalid_reset_7d = observed - Duration::seconds(1);

    let windows = [
        CodexWindow {
            name: CodexWindowName::Weekly,
            remaining_percent: 72.5,
            reset_at: Some(invalid_reset_7d),
        },
        CodexWindow {
            name: CodexWindowName::FiveHours,
            remaining_percent: -0.0,
            reset_at: Some(reset_5h),
        },
    ];
    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &windows,
        },
        fixture.now,
    )
    .unwrap();

    // Inspect snapshot.json on disk: binding marker is derived, no email/salt/email_sha256/raw hash
    let raw = fixture.read_snapshot_raw();
    let raw_email_hash = sha256_hex(EMAIL_A);
    let configured_hash = email_hash(SALT_A, EMAIL_A);
    assert!(!raw.contains(EMAIL_A));
    assert!(!raw.contains(SALT_A));
    assert!(!raw.contains(&configured_hash));
    assert!(!raw.contains(&raw_email_hash));

    let snap = fixture.read_snapshot_json();
    assert_eq!(snap["v"], 1);
    assert_eq!(snap["routes"].as_array().unwrap().len(), 1);
    let route = &snap["routes"][0];
    assert_eq!(route["id"], "codex:personal");
    assert_eq!(route["billing"], "subscription");
    let marker = route["binding"]
        .as_str()
        .expect("snapshot route must carry binding marker");
    assert_eq!(marker.len(), 64);
    assert_ne!(marker, configured_hash);
    assert_ne!(marker, raw_email_hash);

    let limits = route["limits"].as_array().unwrap();
    assert_eq!(limits.len(), 2);
    assert_eq!(limits[0]["window"], "5h");
    assert_eq!(limits[0]["unit"], "percent");
    assert_eq!(limits[0]["source"], "codex_app_server");
    assert_eq!(limits[0]["state"], "fresh");
    assert_eq!(limits[0]["remaining"].as_f64(), Some(0.0));
    assert_eq!(limits[0]["observed_at"], iso(observed));
    assert_eq!(
        limits[0]["expires_at"],
        iso(observed + Duration::seconds(180))
    );
    assert_eq!(limits[0]["reset_at"], iso(reset_5h));

    assert_eq!(limits[1]["window"], "7d");
    assert_eq!(limits[1]["state"], "fresh");
    assert_eq!(limits[1]["remaining"].as_f64(), Some(72.5));
    assert_eq!(
        limits[1]["expires_at"],
        iso(observed + Duration::seconds(180))
    );
    // Invalid reset (< observed_at) must not be preserved
    assert!(limits[1]["reset_at"].is_null());

    // CLI output validates marker and NEVER exposes it
    let (code, result, stdout) = fixture.query("codex:personal");
    assert_eq!(code, 0);
    assert!(!stdout.contains(marker));
    assert!(!stdout.contains("binding"));
    assert!(!stdout.contains(EMAIL_A));
    assert!(!stdout.contains(SALT_A));
    assert!(!stdout.contains(&configured_hash));
    assert_eq!(result["dispatch_authorized"], false);
    assert_eq!(result["routes"][0]["state"], "fresh");
    assert_eq!(
        result["routes"][0]["limits"][0]["remaining"].as_f64(),
        Some(0.0)
    );
    assert_eq!(
        result["routes"][0]["limits"][1]["remaining"].as_f64(),
        Some(72.5)
    );

    // TTL expiration check: fresh at +179s, stale at +180s with zero preserved
    let fresh_proj = read_projection(
        &fixture.profile,
        "codex:personal",
        observed + Duration::seconds(179),
    )
    .unwrap();
    assert_eq!(fresh_proj.exit_code(), 0);
    let stale_proj = read_projection(
        &fixture.profile,
        "codex:personal",
        observed + Duration::seconds(180),
    )
    .unwrap();
    assert_eq!(stale_proj.exit_code(), 4);
    let stale_json = serde_json::to_value(stale_proj).unwrap();
    assert_eq!(stale_json["routes"][0]["state"], "unavailable");
    assert_eq!(stale_json["routes"][0]["limits"][0]["state"], "stale");
    assert_eq!(
        stale_json["routes"][0]["limits"][0]["remaining"].as_f64(),
        Some(0.0)
    );
    assert_eq!(stale_json["routes"][0]["limits"][1]["state"], "stale");
    assert_eq!(
        stale_json["routes"][0]["limits"][1]["remaining"].as_f64(),
        Some(72.5)
    );
}

#[test]
fn missing_window_is_published_as_unknown_and_invalid_inputs_fail_closed() {
    let fixture = Fixture::new();
    let binding = codex_binding(&fixture.profile).unwrap().unwrap();
    let observed = fixture.now - Duration::seconds(5);

    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &[CodexWindow {
                name: CodexWindowName::FiveHours,
                remaining_percent: 45.0,
                reset_at: None,
            }],
        },
        fixture.now,
    )
    .unwrap();

    let (code, result, _) = fixture.query("codex:personal");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["state"], "partial");
    assert_eq!(result["routes"][0]["limits"][0]["window"], "5h");
    assert_eq!(result["routes"][0]["limits"][0]["state"], "fresh");
    assert_eq!(
        result["routes"][0]["limits"][0]["remaining"].as_f64(),
        Some(45.0)
    );
    assert_eq!(result["routes"][0]["limits"][1]["window"], "7d");
    assert_eq!(result["routes"][0]["limits"][1]["state"], "unknown");
    assert!(result["routes"][0]["limits"][1]["remaining"].is_null());

    let before = fixture.read_snapshot_raw();

    // Duplicate window fails without changing snapshot
    assert!(matches!(
        publish_codex(
            &fixture.profile,
            &binding,
            CodexUpdate::Measured {
                observed_at: observed,
                windows: &[
                    CodexWindow {
                        name: CodexWindowName::FiveHours,
                        remaining_percent: 10.0,
                        reset_at: None,
                    },
                    CodexWindow {
                        name: CodexWindowName::FiveHours,
                        remaining_percent: 20.0,
                        reset_at: None,
                    },
                ],
            },
            fixture.now,
        ),
        Err(ReadError::InvalidInput)
    ));
    assert_eq!(fixture.read_snapshot_raw(), before);

    // Out-of-range / NaN remaining_percent fails without changing snapshot
    for bad in [-0.1, 100.1, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            publish_codex(
                &fixture.profile,
                &binding,
                CodexUpdate::Measured {
                    observed_at: observed,
                    windows: &[CodexWindow {
                        name: CodexWindowName::FiveHours,
                        remaining_percent: bad,
                        reset_at: None,
                    }],
                },
                fixture.now,
            ),
            Err(ReadError::InvalidInput)
        ));
    }
    assert_eq!(fixture.read_snapshot_raw(), before);

    // Future observed_at fails without changing snapshot
    assert!(matches!(
        publish_codex(
            &fixture.profile,
            &binding,
            CodexUpdate::Measured {
                observed_at: fixture.now + Duration::seconds(1),
                windows: &[],
            },
            fixture.now,
        ),
        Err(ReadError::InvalidInput)
    ));
    assert_eq!(fixture.read_snapshot_raw(), before);
}

#[test]
fn stale_retains_same_binding_timestamps_and_unavailable_invalidates_prior_values() {
    let fixture = Fixture::new();
    let binding = codex_binding(&fixture.profile).unwrap().unwrap();
    let observed = fixture.now - Duration::seconds(30);
    let reset = observed + Duration::hours(3);

    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &[CodexWindow {
                name: CodexWindowName::FiveHours,
                remaining_percent: 0.0,
                reset_at: Some(reset),
            }],
        },
        fixture.now,
    )
    .unwrap();

    // Stale while still inside 180s TTL marks measured window stale with original timestamps
    let stale_at = fixture.now + Duration::seconds(20);
    publish_codex(&fixture.profile, &binding, CodexUpdate::Stale, stale_at).unwrap();
    let proj = read_projection(&fixture.profile, "codex:personal", stale_at).unwrap();
    assert_eq!(proj.exit_code(), 4);
    let proj_json = serde_json::to_value(proj).unwrap();
    let limits = proj_json["routes"][0]["limits"].as_array().unwrap();
    assert_eq!(limits[0]["state"], "stale");
    assert_eq!(limits[0]["remaining"].as_f64(), Some(0.0));
    assert_eq!(limits[0]["observed_at"], iso(observed));
    assert_eq!(
        limits[0]["expires_at"],
        iso(observed + Duration::seconds(180))
    );
    assert_eq!(limits[0]["reset_at"], iso(reset));
    assert_eq!(limits[1]["state"], "unknown");
    assert!(limits[1]["remaining"].is_null());

    // Unavailable invalidates previous values of the binding
    let unavail_at = stale_at + Duration::seconds(10);
    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Unavailable,
        unavail_at,
    )
    .unwrap();
    let proj = read_projection(&fixture.profile, "codex:personal", unavail_at).unwrap();
    assert_eq!(proj.exit_code(), 4);
    let proj_json = serde_json::to_value(proj).unwrap();
    for limit in proj_json["routes"][0]["limits"].as_array().unwrap() {
        assert_eq!(limit["state"], "unavailable");
        assert!(limit["remaining"].is_null());
        assert!(limit["observed_at"].is_null());
        assert!(limit["expires_at"].is_null());
        assert!(limit["reset_at"].is_null());
    }

    // Subsequent Stale must NOT resurrect invalidated values
    let stale_after_unavail = unavail_at + Duration::seconds(10);
    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Stale,
        stale_after_unavail,
    )
    .unwrap();
    let proj = read_projection(&fixture.profile, "codex:personal", stale_after_unavail).unwrap();
    let proj_json = serde_json::to_value(proj).unwrap();
    for limit in proj_json["routes"][0]["limits"].as_array().unwrap() {
        assert_eq!(limit["state"], "unavailable");
        assert!(limit["remaining"].is_null());
    }
}

#[test]
fn opt_in_reedit_removal_and_forged_marker_block_balances_without_changing_alias() {
    let fixture = Fixture::new();
    let binding_a = codex_binding(&fixture.profile).unwrap().unwrap();
    let observed = fixture.now - Duration::seconds(10);

    publish_codex(
        &fixture.profile,
        &binding_a,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &[
                CodexWindow {
                    name: CodexWindowName::FiveHours,
                    remaining_percent: 61.0,
                    reset_at: None,
                },
                CodexWindow {
                    name: CodexWindowName::Weekly,
                    remaining_percent: 88.0,
                    reset_at: None,
                },
            ],
        },
        fixture.now,
    )
    .unwrap();
    assert_eq!(fixture.query("codex:personal").0, 0);

    // 1. Change email_sha256 in access.json while keeping the same alias "codex:personal"
    fixture.write_access_codex("codex:personal", SALT_A, &email_hash(SALT_A, EMAIL_B));
    let (code, result, _) = fixture.query("codex:personal");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["state"], "unavailable");
    assert!(result["routes"][0]["limits"].as_array().unwrap().is_empty());

    // Old binding cannot publish anymore
    assert!(matches!(
        publish_codex(
            &fixture.profile,
            &binding_a,
            CodexUpdate::Stale,
            fixture.now
        ),
        Err(ReadError::ScopeDenied)
    ));

    // New binding with Stale must NOT reuse old binding's 61.0 / 88.0 values
    let binding_b = codex_binding(&fixture.profile).unwrap().unwrap();
    publish_codex(
        &fixture.profile,
        &binding_b,
        CodexUpdate::Stale,
        fixture.now,
    )
    .unwrap();
    let (code, result, _) = fixture.query("codex:personal");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["state"], "unavailable");
    for limit in result["routes"][0]["limits"].as_array().unwrap() {
        assert_eq!(limit["state"], "unavailable");
        assert!(limit["remaining"].is_null());
    }

    // Re-publish fresh under binding_b, then rotate salt only (same email, same alias)
    publish_codex(
        &fixture.profile,
        &binding_b,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &[
                CodexWindow {
                    name: CodexWindowName::FiveHours,
                    remaining_percent: 50.0,
                    reset_at: None,
                },
                CodexWindow {
                    name: CodexWindowName::Weekly,
                    remaining_percent: 70.0,
                    reset_at: None,
                },
            ],
        },
        fixture.now,
    )
    .unwrap();
    assert_eq!(fixture.query("codex:personal").0, 0);

    fixture.write_access_codex("codex:personal", SALT_B, &email_hash(SALT_B, EMAIL_B));
    let (code, result, _) = fixture.query("codex:personal");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["state"], "unavailable");
    assert!(result["routes"][0]["limits"].as_array().unwrap().is_empty());

    // 2. Remove codex_personal entirely while keeping alias "codex:personal" in allowed_routes
    fixture.write_access(&json!({
        "v": 1,
        "domain_id": "personal",
        "environment_id": "pc-01",
        "allowed_routes": ["codex:personal"]
    }));
    let (code, result, _) = fixture.query("codex:personal");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["state"], "unavailable");
    assert!(result["routes"][0]["limits"].as_array().unwrap().is_empty());
    assert!(matches!(
        publish_codex(
            &fixture.profile,
            &binding_b,
            CodexUpdate::Unavailable,
            fixture.now
        ),
        Err(ReadError::ScopeDenied)
    ));

    // 3. Author writes codex_app_server directly without binding marker or with configured hash
    fixture.write_access_codex("codex:personal", SALT_A, &email_hash(SALT_A, EMAIL_A));
    let forged_without_marker = json!({
        "v": 1,
        "domain_id": "personal",
        "environment_id": "pc-01",
        "generated_at": iso(fixture.now),
        "routes": [{
            "id": "codex:personal",
            "billing": "subscription",
            "limits": [{
                "limit_id": "codex-personal-5h",
                "window": "5h",
                "unit": "percent",
                "state": "fresh",
                "remaining": 95.0,
                "source": "codex_app_server",
                "observed_at": iso(observed),
                "expires_at": iso(observed + Duration::seconds(180))
            }]
        }]
    });
    fixture.write("snapshot.json", &forged_without_marker);
    let (code, result, _) = fixture.query("codex:personal");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["state"], "unavailable");
    assert!(result["routes"][0]["limits"].as_array().unwrap().is_empty());

    // Forged marker equal to email_sha256 (configured hash) must also be rejected
    let mut forged_with_email_hash = forged_without_marker.clone();
    forged_with_email_hash["routes"][0]["binding"] = json!(email_hash(SALT_A, EMAIL_A));
    fixture.write("snapshot.json", &forged_with_email_hash);
    let (code, result, _) = fixture.query("codex:personal");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["state"], "unavailable");
    assert!(result["routes"][0]["limits"].as_array().unwrap().is_empty());

    // publish_snapshot must also strip unauthorized or invalid-binding codex_app_server routes
    let snap: Snapshot = serde_json::from_value(forged_with_email_hash).unwrap();
    publish_snapshot(&fixture.profile, snap, fixture.now).unwrap();
    let written = fixture.read_snapshot_json();
    assert!(written["routes"].as_array().unwrap().is_empty());
}

#[test]
fn publish_codex_conserves_other_authorized_routes_and_drops_leaks_and_wrong_scope() {
    let fixture = Fixture::new();
    let other_dir = Fixture::new();
    other_dir.write_access(&json!({
        "v": 1,
        "domain_id": "personal",
        "environment_id": "pc-02",
        "allowed_routes": ["codex:personal"],
        "codex_personal": {
            "route": "codex:personal",
            "salt": SALT_A,
            "email_sha256": email_hash(SALT_A, EMAIL_A)
        }
    }));

    // Binding from pc-01 must be rejected on pc-02
    let binding_pc01 = codex_binding(&fixture.profile).unwrap().unwrap();
    assert!(matches!(
        publish_codex(
            &other_dir.profile,
            &binding_pc01,
            CodexUpdate::Unavailable,
            fixture.now
        ),
        Err(ReadError::ScopeDenied)
    ));
    assert!(!other_dir.profile.join("snapshot.json").exists());

    // Prepare fixture with claude:local authorized, claude:revoked NOT authorized, and old codex alias
    fixture.write_access(&json!({
        "v": 1,
        "domain_id": "personal",
        "environment_id": "pc-01",
        "allowed_routes": ["codex:personal", "claude:local", "codex:old-alias"],
        "codex_personal": {
            "route": "codex:personal",
            "salt": SALT_A,
            "email_sha256": email_hash(SALT_A, EMAIL_A)
        }
    }));
    let observed = fixture.now - Duration::seconds(10);
    let expires = fixture.now + Duration::minutes(5);
    fixture.write(
        "snapshot.json",
        &json!({
            "v": 1,
            "domain_id": "personal",
            "environment_id": "pc-01",
            "generated_at": iso(observed),
            "routes": [
                {
                    "id": "claude:local",
                    "billing": "subscription",
                    "limits": [{
                        "limit_id": "claude-5h",
                        "window": "5h",
                        "unit": "percent",
                        "state": "fresh",
                        "remaining": 44.0,
                        "source": "claude_status_line",
                        "observed_at": iso(observed),
                        "expires_at": iso(expires)
                    }]
                },
                {
                    "id": "claude:revoked",
                    "billing": "subscription",
                    "limits": [{
                        "limit_id": "revoked-5h",
                        "window": "5h",
                        "unit": "percent",
                        "state": "fresh",
                        "remaining": 99.0,
                        "source": "claude_status_line",
                        "observed_at": iso(observed),
                        "expires_at": iso(expires)
                    }]
                },
                {
                    "id": "codex:old-alias",
                    "billing": "subscription",
                    "binding": sha256_hex("old-binding-token"),
                    "limits": [{
                        "limit_id": "old-codex-5h",
                        "window": "5h",
                        "unit": "percent",
                        "state": "fresh",
                        "remaining": 77.0,
                        "source": "codex_app_server",
                        "observed_at": iso(observed),
                        "expires_at": iso(expires)
                    }]
                }
            ]
        }),
    );

    let binding = codex_binding(&fixture.profile).unwrap().unwrap();
    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &[
                CodexWindow {
                    name: CodexWindowName::FiveHours,
                    remaining_percent: 30.0,
                    reset_at: None,
                },
                CodexWindow {
                    name: CodexWindowName::Weekly,
                    remaining_percent: 60.0,
                    reset_at: None,
                },
            ],
        },
        fixture.now,
    )
    .unwrap();

    let snap = fixture.read_snapshot_json();
    let route_ids: Vec<&str> = snap["routes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert!(route_ids.contains(&"claude:local"));
    assert!(route_ids.contains(&"codex:personal"));
    assert!(!route_ids.contains(&"claude:revoked"));
    assert!(!route_ids.contains(&"codex:old-alias"));

    let (code, result, _) = fixture.query("codex:personal,claude:local");
    assert_eq!(code, 0);
    assert_eq!(result["routes"].as_array().unwrap().len(), 2);
    assert_eq!(result["routes"][1]["id"], "claude:local");
    assert_eq!(
        result["routes"][1]["limits"][0]["remaining"].as_f64(),
        Some(44.0)
    );
}

#[test]
fn publish_codex_recovers_from_corrupted_truncated_or_wrong_scope_snapshot() {
    let fixture = Fixture::new();
    let binding = codex_binding(&fixture.profile).unwrap().unwrap();
    let observed = fixture.now - Duration::seconds(5);

    // Truncated / unreadable snapshot
    fs::write(fixture.profile.join("snapshot.json"), b"{\"v\": 1, ").unwrap();
    assert_eq!(fixture.query("codex:personal").0, 5);

    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &[
                CodexWindow {
                    name: CodexWindowName::FiveHours,
                    remaining_percent: 15.0,
                    reset_at: None,
                },
                CodexWindow {
                    name: CodexWindowName::Weekly,
                    remaining_percent: 40.0,
                    reset_at: None,
                },
            ],
        },
        fixture.now,
    )
    .unwrap();

    let (code, result, _) = fixture.query("codex:personal");
    assert_eq!(code, 0);
    assert_eq!(result["routes"][0]["state"], "fresh");
    assert_eq!(
        result["routes"][0]["limits"][0]["remaining"].as_f64(),
        Some(15.0)
    );

    // Wrong-scope existing snapshot is also cleanly replaced without leaking routes from it
    fixture.write(
        "snapshot.json",
        &json!({
            "v": 1,
            "domain_id": "work",
            "environment_id": "pc-99",
            "generated_at": iso(observed),
            "routes": [{
                "id": "claude:other-scope",
                "billing": "subscription",
                "limits": []
            }]
        }),
    );
    assert_eq!(fixture.query("codex:personal").0, 3);

    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &[
                CodexWindow {
                    name: CodexWindowName::FiveHours,
                    remaining_percent: 22.0,
                    reset_at: None,
                },
                CodexWindow {
                    name: CodexWindowName::Weekly,
                    remaining_percent: 55.0,
                    reset_at: None,
                },
            ],
        },
        fixture.now,
    )
    .unwrap();

    let snap = fixture.read_snapshot_json();
    assert_eq!(snap["routes"].as_array().unwrap().len(), 1);
    assert_eq!(snap["routes"][0]["id"], "codex:personal");
    assert_eq!(fixture.query("codex:personal").0, 0);

    // Non-regular entry (directory) must still fail closed
    fs::remove_file(fixture.profile.join("snapshot.json")).unwrap();
    fs::create_dir(fixture.profile.join("snapshot.json")).unwrap();
    assert!(matches!(
        publish_codex(
            &fixture.profile,
            &binding,
            CodexUpdate::Unavailable,
            fixture.now
        ),
        Err(ReadError::InvalidSnapshot)
    ));
}

#[test]
fn missing_access_file_returns_scope_denied_and_reset_expiration_marks_stale() {
    let fixture = Fixture::new();
    let binding = codex_binding(&fixture.profile).unwrap().unwrap();
    let observed = fixture.now - Duration::seconds(10);
    let reset = observed + Duration::seconds(60);

    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &[
                CodexWindow {
                    name: CodexWindowName::FiveHours,
                    remaining_percent: 0.0,
                    reset_at: Some(reset),
                },
                CodexWindow {
                    name: CodexWindowName::Weekly,
                    remaining_percent: 50.0,
                    reset_at: Some(observed + Duration::days(3)),
                },
            ],
        },
        fixture.now,
    )
    .unwrap();

    // Before reset (and within 180s TTL): fresh
    assert_eq!(
        read_projection(
            &fixture.profile,
            "codex:personal",
            reset - Duration::seconds(1)
        )
        .unwrap()
        .exit_code(),
        0
    );
    // At reset (even before 180s TTL): 5h turns stale, 7d stays fresh -> partial (exit 4)
    let at_reset = read_projection(&fixture.profile, "codex:personal", reset).unwrap();
    assert_eq!(at_reset.exit_code(), 4);
    let at_reset_json = serde_json::to_value(at_reset).unwrap();
    assert_eq!(at_reset_json["routes"][0]["state"], "partial");
    assert_eq!(at_reset_json["routes"][0]["limits"][0]["state"], "stale");
    assert_eq!(
        at_reset_json["routes"][0]["limits"][0]["remaining"].as_f64(),
        Some(0.0)
    );
    assert_eq!(at_reset_json["routes"][0]["limits"][1]["state"], "fresh");

    // Empty windows list publishes both 5h and 7d as unknown
    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &[],
        },
        fixture.now,
    )
    .unwrap();
    let empty_proj = read_projection(&fixture.profile, "codex:personal", fixture.now).unwrap();
    assert_eq!(empty_proj.exit_code(), 4);
    let empty_json = serde_json::to_value(empty_proj).unwrap();
    assert_eq!(empty_json["routes"][0]["state"], "unavailable");
    assert_eq!(empty_json["routes"][0]["limits"][0]["state"], "unknown");
    assert_eq!(empty_json["routes"][0]["limits"][1]["state"], "unknown");

    // Bound alias cannot be spoofed with source="fixture" without matching binding marker
    fixture.write(
        "snapshot.json",
        &json!({
            "v": 1,
            "domain_id": "personal",
            "environment_id": "pc-01",
            "generated_at": iso(fixture.now),
            "routes": [{
                "id": "codex:personal",
                "billing": "subscription",
                "limits": [{
                    "limit_id": "fake-5h",
                    "window": "5h",
                    "unit": "percent",
                    "state": "fresh",
                    "remaining": 99.0,
                    "source": "fixture",
                    "observed_at": iso(observed),
                    "expires_at": iso(observed + Duration::seconds(180))
                }]
            }]
        }),
    );
    let (code, result, _) = fixture.query("codex:personal");
    assert_eq!(code, 4);
    assert_eq!(result["routes"][0]["state"], "unavailable");
    assert!(result["routes"][0]["limits"].as_array().unwrap().is_empty());

    // Missing access.json fails immediately with ScopeDenied (no retry)
    fs::remove_file(fixture.profile.join("access.json")).unwrap();
    assert_eq!(codex_binding(&fixture.profile), Err(ReadError::ScopeDenied));
    assert_eq!(
        publish_codex(
            &fixture.profile,
            &binding,
            CodexUpdate::Unavailable,
            fixture.now
        ),
        Err(ReadError::ScopeDenied)
    );
    assert_eq!(fixture.query("codex:personal").0, 3);
}

#[test]
fn concurrent_readers_observe_complete_codex_snapshots() {
    let fixture = Fixture::new();
    let binding = codex_binding(&fixture.profile).unwrap().unwrap();
    let observed = fixture.now - Duration::seconds(5);
    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Measured {
            observed_at: observed,
            windows: &[
                CodexWindow {
                    name: CodexWindowName::FiveHours,
                    remaining_percent: 0.0,
                    reset_at: None,
                },
                CodexWindow {
                    name: CodexWindowName::Weekly,
                    remaining_percent: 80.0,
                    reset_at: None,
                },
            ],
        },
        fixture.now,
    )
    .unwrap();

    std::thread::scope(|scope| {
        scope.spawn(|| {
            for index in 0..16 {
                let remaining = f64::from(index % 2);
                publish_codex(
                    &fixture.profile,
                    &binding,
                    CodexUpdate::Measured {
                        observed_at: observed,
                        windows: &[
                            CodexWindow {
                                name: CodexWindowName::FiveHours,
                                remaining_percent: remaining,
                                reset_at: None,
                            },
                            CodexWindow {
                                name: CodexWindowName::Weekly,
                                remaining_percent: 80.0,
                                reset_at: None,
                            },
                        ],
                    },
                    fixture.now,
                )
                .unwrap();
            }
        });
        for _ in 0..128 {
            let current = read_projection(&fixture.profile, "codex:personal", fixture.now).unwrap();
            assert_eq!(current.exit_code(), 0);
            let current = serde_json::to_value(current).unwrap();
            assert!(matches!(
                current["routes"][0]["limits"][0]["remaining"].as_f64(),
                Some(0.0) | Some(1.0)
            ));
        }
    });
}

#[cfg(windows)]
#[test]
fn a_locked_snapshot_is_left_alone_instead_of_losing_other_routes() {
    use std::os::windows::fs::OpenOptionsExt;

    let fixture = Fixture::new();
    let binding = codex_binding(&fixture.profile).unwrap().unwrap();
    let path = fixture.profile.join("snapshot.json");
    publish_codex(
        &fixture.profile,
        &binding,
        CodexUpdate::Unavailable,
        fixture.now,
    )
    .unwrap();
    let original = fs::read(&path).unwrap();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert_eq!(
        publish_codex(&fixture.profile, &binding, CodexUpdate::Stale, fixture.now),
        Err(quotadesk_quota_reader::ReadError::LocalUnavailable)
    );
    drop(locked);
    assert_eq!(fs::read(&path).unwrap(), original);
}
