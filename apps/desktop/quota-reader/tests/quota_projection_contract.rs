use quotadesk_quota_reader::{
    Access, IDENTIFIER, Measurement, Provider, Publisher, ReadError, Refresh, Route, Selection,
    State, answer_refresh, pause_access, read_projection, refresh_requested,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};
use time::{Duration, OffsetDateTime};

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    directory: PathBuf,
    access: Access,
    publisher: Publisher,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let base = if cfg!(target_os = "macos") {
            root.join("Library/Application Support")
        } else {
            root.clone()
        };
        let directory = base.join(IDENTIFIER).join("quota-reader");
        fs::create_dir_all(&directory).unwrap();
        let mut access = Access::new_local().unwrap();
        access.link_codex("person@example.com").unwrap();
        access.save(&directory).unwrap();
        let publisher = Publisher::new(directory.clone());
        Self {
            _temp: temp,
            root,
            directory,
            access,
            publisher,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quotadesk-cli"));
        command
            .env("LOCALAPPDATA", &self.root)
            .env("HOME", &self.root)
            .env("XDG_DATA_HOME", &self.root);
        command
    }

    fn query(&self, args: &[&str]) -> (i32, String, Value) {
        let output = self.command().args(args).output().unwrap();
        assert!(output.stderr.is_empty());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout.lines().count(), 1, "{stdout}");
        (
            output.status.code().unwrap(),
            stdout.trim().into(),
            serde_json::from_str(&stdout).unwrap(),
        )
    }

    fn publish(&mut self, remaining: f64, state: State) -> Result<(), ReadError> {
        let now = OffsetDateTime::now_utc();
        let window = Some(Measurement {
            source: None,
            remaining,
            observed_at: now,
            reset_at: None,
            source_updated_at: None,
        });
        let binding = self.access.codex_binding().unwrap();
        let routes = self
            .access
            .allowed_routes
            .iter()
            .map(|route| Route::new(route, state, &[window, window], Some(&binding)))
            .collect::<Vec<_>>();
        self.publisher.publish(&routes, now)
    }

    /// Measured some seconds ago. The routes that are not here are off.
    fn publish_aged(&mut self, ages: &[(&str, i64)]) {
        let now = OffsetDateTime::now_utc();
        let binding = self.access.codex_binding().unwrap();
        let route = |id: &String| {
            let window = ages.iter().find(|(route, _)| route == id).map(|(_, age)| {
                let observed_at = now - Duration::seconds(*age);
                Measurement {
                    source: None,
                    remaining: (age % 100) as f64,
                    observed_at,
                    reset_at: None,
                    source_updated_at: None,
                }
            });
            let state = window.map_or(State::Disabled, |_| State::Fresh);
            Route::new(id, state, &[window, window], Some(&binding))
        };
        let routes: Vec<_> = self.access.allowed_routes.iter().map(route).collect();
        self.publisher.publish(&routes, now).unwrap();
    }

    /// What the application does when an agent asks for a new number of Claude.
    fn answer_claude(&mut self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !refresh_requested(&self.directory, Provider::Claude) {
            assert!(std::time::Instant::now() < deadline, "nobody asked");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        self.publish_aged(&[("claude:local", 3)]);
        answer_refresh(&self.directory, Provider::Claude);
    }

    fn read(&self) -> Value {
        serde_json::to_value(
            read_projection(&self.directory, Selection::All, OffsetDateTime::now_utc()).unwrap(),
        )
        .unwrap()
    }
}

fn inactive(value: &Value) {
    assert_eq!(value["collector"], "inactive");
    assert_eq!(value["routes"].as_array().unwrap().len(), 5);
    for route in value["routes"].as_array().unwrap() {
        assert_eq!(route["state"], "unavailable");
        for limit in route["limits"].as_array().unwrap() {
            assert_eq!(limit["state"], "unavailable");
            assert!(limit["remaining"].is_null());
        }
    }
}

#[cfg(windows)]
#[test]
fn blocked_replace_with_zero_withdraws_the_whole_file() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut fixture = Fixture::new();
    fixture.publish(40.0, State::Fresh).unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(fixture.directory.join("snapshot.json"))
        .unwrap();
    assert_eq!(
        fixture.publish(0.0, State::Fresh),
        Err(ReadError::LocalUnavailable)
    );
    inactive(&fixture.read());
    drop(held);
    inactive(&fixture.read());
    fixture.publish(0.0, State::Fresh).unwrap();
    let value = fixture.read();
    assert_eq!(value["collector"], "active");
    assert_eq!(value["routes"][0]["limits"][0]["state"], "fresh");
    assert_eq!(
        value["routes"][0]["limits"][0]["remaining"].as_f64(),
        Some(0.0)
    );
}

#[cfg(windows)]
#[test]
fn locked_access_withdraws_even_after_access_becomes_readable_again() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut fixture = Fixture::new();
    fixture.publish(40.0, State::Fresh).unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(fixture.directory.join("access.json"))
        .unwrap();
    assert!(fixture.publish(0.0, State::Fresh).is_err());
    assert_eq!(fixture.query(&["quota", "--all", "--json"]).0, 5);
    drop(held);
    inactive(&fixture.read());
    fixture.publish(0.0, State::Fresh).unwrap();
    assert_eq!(fixture.read()["collector"], "active");
}

#[test]
fn invalid_access_and_bad_writes_release_the_lock_for_every_state() {
    let mut fixture = Fixture::new();
    let path = fixture.directory.join("access.json");
    for state in [
        State::Fresh,
        State::Stale,
        State::Unavailable,
        State::Disabled,
        State::Unknown,
        State::Ambiguous,
    ] {
        fixture.publish(40.0, State::Fresh).unwrap();
        fs::write(&path, b"{").unwrap();
        assert!(fixture.publish(0.0, state).is_err());
        fixture.access.save(&fixture.directory).unwrap();
        inactive(&fixture.read());

        fixture.publish(40.0, State::Fresh).unwrap();
        let snapshot = fixture.directory.join("snapshot.json");
        let retired = fixture.directory.join("retired.json");
        fs::rename(&snapshot, &retired).unwrap();
        fs::create_dir(&snapshot).unwrap();
        assert!(fixture.publish(0.0, state).is_err());
        fs::remove_dir(&snapshot).unwrap();
        fs::rename(retired, snapshot).unwrap();
        inactive(&fixture.read());
    }
}

#[test]
fn old_snapshot_versions_are_rejected_without_a_lock() {
    let mut fixture = Fixture::new();
    fixture.publish(40.0, State::Fresh).unwrap();
    fixture.publisher.withdraw();
    let path = fixture.directory.join("snapshot.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(value["v"], 2);
    value["v"] = json!(1);
    fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
    let (code, _, value) = fixture.query(&["quota", "--all", "--json"]);
    assert_eq!(code, 5);
    assert_eq!(value, json!({"v":1,"error":"invalid_snapshot"}));
}

#[test]
fn inactive_until_first_publication_and_again_when_publisher_closes() {
    let mut fixture = Fixture::new();
    inactive(&fixture.read());
    fixture.publish(40.0, State::Fresh).unwrap();
    let Fixture {
        publisher,
        directory,
        _temp,
        ..
    } = fixture;
    drop(publisher);
    inactive(
        &serde_json::to_value(
            read_projection(&directory, Selection::All, OffsetDateTime::now_utc()).unwrap(),
        )
        .unwrap(),
    );
}

/// The length of the folder changes with the name of the user.
#[test]
fn the_files_keep_their_names_whatever_the_length_of_the_folder() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    for length in 1..=8 {
        let directory = root.join("a".repeat(length));
        fs::create_dir(&directory).unwrap();
        Access::new_local().unwrap().save(&directory).unwrap();
        let mut publisher = Publisher::new(directory.clone());
        for _ in 0..3 {
            publisher.publish(&[], OffsetDateTime::now_utc()).unwrap();
        }
        let mut names: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "access.json",
                "publisher.lock",
                "snapshot.json",
                "snapshot.lock"
            ],
            "{length}"
        );
    }
}

#[test]
fn a_second_publisher_never_touches_the_file_of_the_first() {
    let mut fixture = Fixture::new();
    fixture.publish(0.0, State::Fresh).unwrap();
    let mut first = std::mem::replace(
        &mut fixture.publisher,
        Publisher::new(fixture.directory.clone()),
    );
    let codex = |fixture: &Fixture| fixture.read()["routes"][0]["limits"][0]["remaining"].as_f64();
    assert_eq!(
        fixture.publish(80.0, State::Fresh),
        Err(ReadError::LocalUnavailable)
    );
    assert_eq!(codex(&fixture), Some(0.0));
    first.withdraw();
    assert!(fixture.publish(80.0, State::Fresh).is_err());
    inactive(&fixture.read());
    drop(first);
    fixture.publish(80.0, State::Fresh).unwrap();
    assert_eq!(codex(&fixture), Some(80.0));
}

#[test]
fn access_that_is_off_is_told_apart_from_a_route_that_is_not_allowed() {
    let mut fixture = Fixture::new();
    fixture.publish(40.0, State::Fresh).unwrap();
    let other = ["quota", "--allow", "claude:other", "--json"];
    assert_eq!(fixture.query(&other).2["error"], "scope_denied");
    fixture.publisher.withdraw();
    pause_access(&fixture.directory).unwrap();
    for args in [&["quota", "--all", "--json"][..], &other[..]] {
        let (code, _, value) = fixture.query(args);
        assert_eq!((code, &value["error"]), (5, &json!("local_unavailable")));
    }
}

#[test]
fn expires_using_provider_ttl_and_reset_with_original_dates() {
    let mut fixture = Fixture::new();
    let now = OffsetDateTime::now_utc();
    let observed = now - Duration::seconds(25);
    let measurement = Some(Measurement {
        source: None,
        remaining: 0.0,
        observed_at: observed,
        reset_at: Some(observed + Duration::seconds(30)),
        source_updated_at: None,
    });
    let routes = [Route::new(
        "claude:local",
        State::Fresh,
        &[measurement],
        None,
    )];
    fixture.publisher.publish(&routes, now).unwrap();
    let project = |now| {
        read_projection(
            &fixture.directory,
            Selection::Routes(&["claude:local"]),
            now,
        )
        .unwrap()
    };
    let fresh = project(now);
    let value = serde_json::to_value(&fresh).unwrap();
    assert_eq!(value["dispatch_authorized"], false);
    assert_eq!(value["routes"][0]["limits"][0]["state"], "fresh");
    assert_eq!(value["routes"][0]["limits"][1]["state"], "unknown");
    assert!(fresh.compact()["routes"]["claude:local"]["7d"].is_null());
    assert_eq!(fresh.compact()["routes"]["claude:local"]["5h"], 0.0);
    let expired = project(now + Duration::seconds(6));
    let compact = &expired.compact()["routes"]["claude:local"];
    assert!(compact["5h"].is_null() && compact["expires_at"].is_null());
    let expired = serde_json::to_value(expired).unwrap();
    assert_eq!(expired["routes"][0]["limits"][0]["state"], "stale");
    assert_eq!(expired["routes"][0]["limits"][0]["remaining"], 0.0);
    assert_eq!(
        expired["routes"][0]["limits"][0]["observed_at"],
        value["routes"][0]["limits"][0]["observed_at"]
    );
    // The file itself does not call current what has already expired when it is written.
    let later = now + Duration::seconds(6);
    fixture.publisher.publish(&routes, later).unwrap();
    let file = fs::read(fixture.directory.join("snapshot.json")).unwrap();
    let file: Value = serde_json::from_slice(&file).unwrap();
    assert_eq!(file["routes"][0]["limits"][0]["state"], "stale");
}

#[test]
fn concurrent_readers_only_see_current_or_newer_balances_during_successful_publications() {
    let mut fixture = Fixture::new();
    fixture.publish(0.0, State::Fresh).unwrap();
    let completed = AtomicUsize::new(0);
    let directory = fixture.directory.clone();
    std::thread::scope(|scope| {
        for _ in 0..5 {
            scope.spawn(|| {
                for _ in 0..300 {
                    let before = completed.load(Ordering::Acquire);
                    let projection =
                        read_projection(&directory, Selection::All, OffsetDateTime::now_utc())
                            .unwrap()
                            .compact();
                    assert_eq!(projection["collector"], "active");
                    let amount = projection["routes"]["codex:local"]["5h"].as_f64().unwrap();
                    assert!(amount >= before as f64, "{amount} < {before}");
                }
            });
        }
        for value in 1..=70 {
            fixture.publish(value as f64, State::Fresh).unwrap();
            completed.store(value, Ordering::Release);
        }
    });
}

#[test]
fn an_agent_only_asks_for_what_is_old_and_learns_what_stayed_so() {
    let mut fixture = Fixture::new();
    let directory = fixture.directory.clone();
    let ages = |claude| {
        [
            ("codex:local", 10),
            ("claude:local", claude),
            ("antigravity:local/gemini", 90),
            ("antigravity:local/claude-gpt", 90),
        ]
    };
    let requests = || {
        let mut names: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("refresh-"))
            .collect();
        names.sort();
        names
    };
    let ask = |selection, seconds| {
        Refresh::ask(
            &directory,
            selection,
            std::time::Duration::from_secs(seconds),
        )
        .unwrap()
    };
    let missing = |refresh: &Refresh| refresh.read().unwrap().compact()["not_refreshed"].clone();
    let both_groups = json!(["antigravity:local/gemini", "antigravity:local/claude-gpt"]);

    fixture.publish_aged(&ages(200));
    let mut first = ask(Selection::All, 60);
    // Neither the one that is recent nor the one that is off.
    assert_eq!(requests(), ["refresh-antigravity", "refresh-claude"]);
    let mut second = ask(Selection::Routes(&["claude:local"]), 60);
    assert!(!first.settled() && !second.settled());
    fixture.publish_aged(&ages(0));
    answer_refresh(&directory, Provider::Claude);
    assert!(second.settled() && !first.settled());
    assert_eq!(missing(&second), json!([]));
    // The application tried, and has nothing newer.
    answer_refresh(&directory, Provider::Antigravity);
    assert!(first.settled());
    assert_eq!(missing(&first), both_groups);
    let kept = first.read().unwrap().compact();
    assert_eq!(kept["routes"]["antigravity:local/gemini"]["5h"], 90.0);

    // Nobody waits past the limit, nor for an application that has closed.
    assert!(ask(Selection::All, 0).settled());
    assert_eq!(requests(), ["refresh-antigravity"]);
    let mut waiting = ask(Selection::All, 60);
    assert!(!waiting.settled());
    fixture.publisher.withdraw();
    assert!(waiting.settled());
    answer_refresh(&directory, Provider::Antigravity);
    let mut late = ask(Selection::All, 60);
    assert!(late.settled() && requests().is_empty());
    assert_eq!(missing(&late).as_array().unwrap().len(), 5);
}

#[test]
#[cfg(windows)]
fn a_read_only_request_does_not_keep_the_agent_waiting() {
    let mut fixture = Fixture::new();
    fixture.publish_aged(&[("claude:local", 200)]);
    let request = fixture.directory.join("refresh-claude");
    fs::write(&request, []).unwrap();
    let permissions = fs::metadata(&request).unwrap().permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&request, read_only).unwrap();

    let mut refresh = Refresh::ask(
        &fixture.directory,
        Selection::Routes(&["claude:local"]),
        std::time::Duration::from_secs(60),
    )
    .unwrap();
    let settled = refresh.settled();
    fs::set_permissions(&request, permissions).unwrap();
    assert!(settled);
    assert_eq!(
        refresh.read().unwrap().compact()["not_refreshed"],
        json!(["claude:local"])
    );
}

#[test]
fn the_cli_waits_for_the_new_number() {
    let mut fixture = Fixture::new();
    fixture.publish_aged(&[("claude:local", 200)]);
    let args = ["quota", "--allow", "claude:local", "--compact", "--refresh"];
    let child = fixture
        .command()
        .args(args)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    fixture.answer_claude();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["routes"]["claude:local"]["5h"], 3.0);
    assert_eq!(value["not_refreshed"], json!([]));
    assert!(fixture.query(&args[..4]).2.get("not_refreshed").is_none());
    assert_eq!(fixture.query(&["quota", "--refresh"]).0, 2);
}

#[test]
fn stdio_mcp_matches_cli_and_file_for_both_formats_and_errors() {
    let mut fixture = Fixture::new();
    fixture.publish(40.0, State::Fresh).unwrap();
    let mut child = fixture
        .command()
        .args(["mcp", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut send = child.stdin.take().unwrap();
    let mut receive = BufReader::new(child.stdout.take().unwrap());
    let mut exchange = |id: u64, method: &str, params: Value| {
        let mut request = json!({"jsonrpc":"2.0","method":method,"params":params});
        if id > 0 {
            request["id"] = json!(id);
        }
        writeln!(&mut send, "{request}").unwrap();
        send.flush().unwrap();
        if id == 0 {
            return Value::Null;
        }
        let mut line = String::new();
        receive.read_line(&mut line).unwrap();
        let message: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(message["id"], id, "{message}");
        assert!(message["error"].is_null(), "{message}");
        message["result"].clone()
    };
    let init = exchange(
        1,
        "initialize",
        json!({"protocolVersion":"2025-11-25","capabilities":{},
        "clientInfo":{"name":"integration-test","version":"1"}}),
    );
    assert!(init["capabilities"]["tools"].is_object());
    assert_eq!(init["serverInfo"]["name"], "quotadesk");
    exchange(0, "notifications/initialized", json!({}));
    let tools = exchange(2, "tools/list", json!({}));
    assert_eq!(tools["tools"].as_array().unwrap().len(), 1);
    assert_eq!(
        tools["tools"][0]["inputSchema"]["additionalProperties"],
        false
    );
    assert!(tools["tools"][0]["outputSchema"].is_object());
    fn parity(result: &Value, expected: &(i32, String, Value), error: bool) {
        assert_eq!(result["isError"], error);
        assert_eq!(result["structuredContent"], expected.2);
        assert_eq!(result["content"][0]["text"], expected.1);
    }
    for compact in [false, true] {
        let flag = if compact { "--compact" } else { "--json" };
        let result = exchange(
            3,
            "tools/call",
            json!({"name":"quota_status","arguments":{"compact":compact}}),
        );
        let cli = fixture.query(&["quota", "--all", flag]);
        parity(&result, &cli, false);
        let file = read_projection(
            &fixture.directory,
            Selection::All,
            OffsetDateTime::now_utc(),
        )
        .unwrap();
        assert_eq!(
            cli.2,
            if compact {
                file.compact()
            } else {
                serde_json::to_value(file).unwrap()
            }
        );
    }
    for (arguments, allow) in [
        (json!({"allow":[]}), ""),
        (json!({"unsupported":true}), ""),
        (json!({"allow":null}), ""),
        (json!({"allow":["claude:foreign"]}), "claude:foreign"),
        (
            json!({"allow":["claude:local","claude:local"]}),
            "claude:local,claude:local",
        ),
    ] {
        let result = exchange(
            4,
            "tools/call",
            json!({"name":"quota_status","arguments":arguments}),
        );
        parity(
            &result,
            &fixture.query(&["quota", "--allow", allow, "--json"]),
            true,
        );
    }
    let arguments = json!({"compact":true,"refresh":true});
    let call = json!({"name":"quota_status","arguments":arguments});
    let result = exchange(4, "tools/call", call.clone());
    let cli = fixture.query(&["quota", "--all", "--compact", "--refresh"]);
    parity(&result, &cli, false);
    assert_eq!(cli.2["not_refreshed"], json!([]));
    fixture.publish_aged(&[("claude:local", 200)]);
    let result = std::thread::scope(|scope| {
        scope.spawn(|| fixture.answer_claude());
        exchange(4, "tools/call", call)
    });
    let answer = &result["structuredContent"];
    assert_eq!(answer["routes"]["claude:local"]["7d"], 3.0);
    assert_eq!(answer["not_refreshed"], json!([]));
    fixture.publisher.withdraw();
    let result = exchange(5, "tools/call", json!({"name":"quota_status"}));
    parity(
        &result,
        &fixture.query(&["quota", "--all", "--json"]),
        false,
    );
    inactive(&result["structuredContent"]);
    drop(exchange);
    drop(send);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("MCP server did not exit after EOF");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert!(status.success(), "{status}");
    let mut extra = String::new();
    assert_eq!(receive.read_line(&mut extra).unwrap(), 0, "{extra}");
    assert!(child.wait_with_output().unwrap().stderr.is_empty());
}

#[test]
fn crash_publisher_helper() {
    let Some(directory) = std::env::var_os("QUOTADESK_CRASH_FIXTURE") else {
        return;
    };
    let directory = PathBuf::from(directory);
    let mut publisher = Publisher::new(directory);
    let now = OffsetDateTime::now_utc();
    let window = Some(Measurement {
        source: None,
        remaining: 40.0,
        observed_at: now,
        reset_at: None,
        source_updated_at: None,
    });
    publisher
        .publish(
            &[Route::new(
                "claude:local",
                State::Fresh,
                &[window, window],
                None,
            )],
            now,
        )
        .unwrap();
    println!("LOCKED");
    std::io::stdout().flush().unwrap();
    std::thread::park_timeout(std::time::Duration::from_secs(10));
    drop(publisher);
}

#[test]
fn killing_the_publisher_withdraws_without_changing_the_file() {
    let fixture = Fixture::new();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_publisher_helper", "--nocapture"])
        .env("QUOTADESK_CRASH_FIXTURE", &fixture.directory)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    assert!(stdout.lines().any(|line| line.unwrap() == "LOCKED"));
    let path = fixture.directory.join("snapshot.json");
    let before = fs::read(&path).unwrap();
    assert_eq!(fixture.read()["collector"], "active");
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    inactive(&fixture.read());
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn rejects_malformed_oversized_and_wrong_clock_or_scope_snapshots() {
    let mut fixture = Fixture::new();
    fixture.publish(40.0, State::Fresh).unwrap();
    fixture.publisher.withdraw();
    let path = fixture.directory.join("snapshot.json");
    let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for payload in [b"{".to_vec(), vec![b' '; 256 * 1024 + 1]] {
        fs::write(&path, payload).unwrap();
        assert_eq!(fixture.query(&["quota", "--all", "--json"]).0, 5);
    }
    for (field, value, code) in [
        ("generated_at", json!("2099-01-01T00:00:00Z"), 5),
        ("environment_id", json!("wrong"), 3),
        ("unknown_field", json!(true), 5),
    ] {
        let mut wrong = original.clone();
        wrong[field] = value;
        fs::write(&path, serde_json::to_vec(&wrong).unwrap()).unwrap();
        assert_eq!(fixture.query(&["quota", "--all", "--json"]).0, code);
    }
    fs::remove_file(path).unwrap();
    fs::create_dir(fixture.directory.join("snapshot.json")).unwrap();
    assert_eq!(fixture.query(&["quota", "--all", "--json"]).0, 5);
}
