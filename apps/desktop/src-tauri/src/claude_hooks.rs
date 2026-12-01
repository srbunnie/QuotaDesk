use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::{SocketAddr, TcpListener as StdTcpListener},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};

const PORT: u16 = 32871;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 512 * 1024;
const MAX_SESSIONS: usize = 128;
const WORKING_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const WAITING_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const SESSION_FORGET: Duration = Duration::from_secs(2 * 60 * 60);

#[derive(Clone)]
pub struct ClaudeHooks {
    sessions: Arc<Mutex<SessionMonitor>>,
    notify_pending: Arc<AtomicBool>,
    sound_on_attention: Arc<AtomicBool>,
    listener_error: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct PendingNotice {
    project: String,
    kind: &'static str,
}

#[derive(Clone)]
pub struct ClaudeActivity {
    pub state: &'static str,
    pub detail: String,
    pub source: String,
    pub updated_at: Option<SystemTime>,
}

#[derive(Clone, Serialize)]
pub struct PendingSession {
    pub project: String,
    pub kind: String,
    pub since_ms: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SessionStateKind {
    Idle,
    Working,
    Waiting,
}

struct SessionState {
    state: SessionStateKind,
    at: SystemTime,
    detail: String,
    pending_kind: Option<&'static str>,
    project: Option<String>,
}

#[derive(Default)]
struct SessionMonitor {
    sessions: HashMap<String, SessionState>,
    event_count: u64,
    last_event: Option<SystemTime>,
}

#[derive(Deserialize)]
struct HookPayload {
    session_id: String,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(default)]
    notification_type: Option<String>,
}

impl ClaudeHooks {
    pub fn start(app: tauri::AppHandle, notify_pending: bool, sound_on_attention: bool) -> Self {
        let sessions = Arc::new(Mutex::new(SessionMonitor::default()));
        let notify_pending = Arc::new(AtomicBool::new(notify_pending));
        let sound_on_attention = Arc::new(AtomicBool::new(sound_on_attention));
        let listener_error = match StdTcpListener::bind(("127.0.0.1", PORT)) {
            Ok(listener) => match listener.set_nonblocking(true) {
                Ok(()) => {
                    let listener_sessions = Arc::clone(&sessions);
                    let listener_notifications = Arc::clone(&notify_pending);
                    let listener_sound = Arc::clone(&sound_on_attention);
                    tauri::async_runtime::spawn(async move {
                        if let Ok(listener) = TcpListener::from_std(listener) {
                            serve(
                                listener,
                                listener_sessions,
                                listener_notifications,
                                listener_sound,
                                app,
                            )
                            .await;
                        }
                    });
                    None
                }
                Err(_) => Some(format!(
                    "Não foi possível iniciar os hooks locais do Claude Code na porta {PORT}"
                )),
            },
            Err(_) => Some(format!(
                "Porta local {PORT} ocupada; hooks do Claude Code indisponíveis"
            )),
        };
        Self {
            sessions,
            notify_pending,
            sound_on_attention,
            listener_error,
        }
    }

    pub fn set_notify_pending(&self, enabled: bool) {
        self.notify_pending.store(enabled, Ordering::Relaxed);
    }

    pub fn set_sound_on_attention(&self, enabled: bool) {
        self.sound_on_attention.store(enabled, Ordering::Relaxed);
    }

    pub fn pending_sessions(&self, now: SystemTime) -> Vec<PendingSession> {
        if self.listener_error.is_some() {
            return Vec::new();
        }
        let mut monitor = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        monitor.sessions.retain(|_, session| {
            now.duration_since(session.at).unwrap_or_default() <= SESSION_FORGET
        });
        let mut pending = monitor
            .sessions
            .values()
            .filter_map(|session| {
                let kind = session.pending_kind?;
                let age = now.duration_since(session.at).unwrap_or_default();
                (session.state == SessionStateKind::Waiting && age <= WAITING_TIMEOUT).then(|| {
                    PendingSession {
                        project: session.project.clone().unwrap_or_else(|| "sessão".into()),
                        kind: kind.to_owned(),
                        since_ms: session
                            .at
                            .duration_since(SystemTime::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_millis() as u64,
                    }
                })
            })
            .collect::<Vec<_>>();
        pending.sort_by_key(|session| session.since_ms);
        pending
    }

    pub fn activity(&self, now: SystemTime) -> ClaudeActivity {
        if let Some(error) = &self.listener_error {
            return ClaudeActivity {
                state: "unknown",
                detail: error.clone(),
                source: "Hooks do Claude Code em loopback".into(),
                updated_at: None,
            };
        }

        let mut monitor = self
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        monitor.sessions.retain(|_, session| {
            now.duration_since(session.at).unwrap_or_default() <= SESSION_FORGET
        });

        let mut active: Vec<_> = monitor
            .sessions
            .values()
            .filter_map(|session| {
                let age = now.duration_since(session.at).unwrap_or_default();
                let (state, detail) = match session.state {
                    SessionStateKind::Working if age > WORKING_TIMEOUT => {
                        (SessionStateKind::Waiting, "Sem eventos há mais de 10 min")
                    }
                    SessionStateKind::Waiting if age > WAITING_TIMEOUT => {
                        (SessionStateKind::Idle, session.detail.as_str())
                    }
                    state => (state, session.detail.as_str()),
                };
                (state != SessionStateKind::Idle).then_some((session, state, detail))
            })
            .collect();

        active.sort_by_key(|(session, state, _)| (*state == SessionStateKind::Working, session.at));
        let working_count = active
            .iter()
            .filter(|(_, state, _)| *state == SessionStateKind::Working)
            .count();
        if let Some((session, state, effective_detail)) = active.last() {
            let state = if *state == SessionStateKind::Working {
                "working"
            } else {
                "waiting"
            };
            let pending_requests: Vec<_> = monitor
                .sessions
                .values()
                .filter_map(|session| {
                    (session.pending_kind.is_some()
                        && now.duration_since(session.at).unwrap_or_default() <= WAITING_TIMEOUT)
                        .then(|| {
                            format!(
                                "{} ({})",
                                session.project.as_deref().unwrap_or("sessão"),
                                session.pending_kind.unwrap_or("resposta")
                            )
                        })
                })
                .collect();
            let pending_count = pending_requests.len();
            let activity_detail = if working_count > 1 {
                format!("{working_count} sessões ativas")
            } else {
                (*effective_detail).to_owned()
            };
            let detail = if pending_count > 0 {
                format!(
                    "{} · aguardando {}",
                    activity_detail,
                    pending_requests.join(", ")
                )
            } else {
                activity_detail
            };
            return ClaudeActivity {
                state,
                detail,
                source: "Eventos locais do Claude Code · sem leitura de prompts".into(),
                updated_at: Some(session.at),
            };
        }

        let last_event = monitor.last_event;
        let detail = if last_event.is_some() {
            "Nenhuma sessão do Claude Code em atividade".into()
        } else {
            "Aguardando evento dos hooks locais do Claude Code".into()
        };
        ClaudeActivity {
            state: "idle",
            detail,
            source: if last_event.is_some() {
                format!(
                    "Hooks em 127.0.0.1:{PORT} · {} eventos nesta execução",
                    monitor.event_count
                )
            } else {
                format!("Hooks locais em 127.0.0.1:{PORT}")
            },
            updated_at: last_event,
        }
    }
}

async fn serve(
    listener: TcpListener,
    sessions: Arc<Mutex<SessionMonitor>>,
    notify_pending: Arc<AtomicBool>,
    sound_on_attention: Arc<AtomicBool>,
    app: tauri::AppHandle,
) {
    let connections = Arc::new(Semaphore::new(8));
    loop {
        let (stream, address) = match listener.accept().await {
            Ok(connection) => connection,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let Ok(permit) = Arc::clone(&connections).try_acquire_owned() else {
            drop(stream);
            continue;
        };
        let sessions = Arc::clone(&sessions);
        let notify_pending = Arc::clone(&notify_pending);
        let sound_on_attention = Arc::clone(&sound_on_attention);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let _permit = permit;
            let _ = handle_connection(
                stream,
                address,
                sessions,
                notify_pending,
                sound_on_attention,
                Some(app),
            )
            .await;
        });
    }
}

async fn handle_connection(
    mut stream: TcpStream,
    address: SocketAddr,
    sessions: Arc<Mutex<SessionMonitor>>,
    notify_pending: Arc<AtomicBool>,
    sound_on_attention: Arc<AtomicBool>,
    app: Option<tauri::AppHandle>,
) -> Result<(), ()> {
    let _ = stream.set_nodelay(true);
    let request = tokio::time::timeout(Duration::from_secs(3), read_request(&mut stream)).await;
    let response = match request {
        Ok(Ok((method, path, headers, body))) => {
            if !address.ip().is_loopback()
                || headers.contains_key("origin")
                || !matches!(
                    headers.get("host").map(String::as_str),
                    Some("127.0.0.1:32871" | "localhost:32871")
                )
            {
                404
            } else if method != "POST" || !path.starts_with("/claude/") {
                404
            } else if !headers
                .get("content-type")
                .is_some_and(|value| value.to_ascii_lowercase().starts_with("application/json"))
            {
                415
            } else {
                let event = &path["/claude/".len()..];
                match apply_event(&sessions, event, &body, SystemTime::now()) {
                    Ok(notice) => {
                        if let Some(notice) = notice {
                            if sound_on_attention.load(Ordering::Relaxed)
                                && let Some(app) = app.as_ref()
                            {
                                use tauri::Emitter;
                                let _ = app.emit("quotadesk:attention-sound", ());
                            }
                            if notify_pending.load(Ordering::Relaxed)
                                && let Some(app) = app.as_ref()
                            {
                                show_pending_notification(app, notice);
                            }
                        }
                        200
                    }
                    Err(status) => status,
                }
            }
        }
        Ok(Err(status)) => status,
        Err(_) => 408,
    };
    let status = response;
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        _ => "Bad Request",
    };
    let reply =
        format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    stream.write_all(reply.as_bytes()).await.map_err(|_| ())?;
    Ok(())
}

#[cfg(feature = "native-notifications")]
fn show_pending_notification(app: &tauri::AppHandle, notice: PendingNotice) {
    use tauri_plugin_notification::NotificationExt;

    let body = format!(
        "Claude Code: {} — {}",
        notice.project,
        notice.kind.to_lowercase()
    );
    let _ = app
        .notification()
        .builder()
        .title("Aguardando você")
        .body(body)
        .show();
}

#[cfg(not(feature = "native-notifications"))]
fn show_pending_notification(_app: &tauri::AppHandle, _notice: PendingNotice) {}

async fn read_request(
    stream: &mut TcpStream,
) -> Result<(String, String, HashMap<String, String>, Vec<u8>), u16> {
    let mut bytes = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        if let Some(position) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break position;
        }
        if bytes.len() >= MAX_HEADER_BYTES {
            return Err(431);
        }
        let read = stream.read(&mut chunk).await.map_err(|_| 400u16)?;
        if read == 0 {
            return Err(400);
        }
        bytes.extend_from_slice(&chunk[..read]);
    };
    let header = std::str::from_utf8(&bytes[..header_end]).map_err(|_| 400u16)?;
    let mut lines = header.split("\r\n");
    let mut request_parts = lines.next().ok_or(400u16)?.split_whitespace();
    let method = request_parts.next().ok_or(400u16)?.to_owned();
    let path = request_parts.next().ok_or(400u16)?.to_owned();
    if request_parts
        .next()
        .is_none_or(|version| !version.starts_with("HTTP/1."))
    {
        return Err(400);
    }
    let mut headers = HashMap::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Err(400);
        };
        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
    }
    if headers.contains_key("transfer-encoding") {
        return Err(400);
    }
    let length = headers
        .get("content-length")
        .ok_or(411u16)?
        .parse::<usize>()
        .map_err(|_| 400u16)?;
    if length == 0 {
        return Err(400);
    }
    if length > MAX_BODY_BYTES {
        return Err(413);
    }
    let body_start = header_end + 4;
    let mut body = bytes[body_start..].to_vec();
    if body.len() > length {
        body.truncate(length);
    }
    if body.len() < length {
        let remaining = length - body.len();
        let mut rest = vec![0; remaining];
        stream.read_exact(&mut rest).await.map_err(|_| 400u16)?;
        body.extend_from_slice(&rest);
    }
    Ok((method, path, headers, body))
}

fn apply_event(
    monitor: &Arc<Mutex<SessionMonitor>>,
    event: &str,
    body: &[u8],
    now: SystemTime,
) -> Result<Option<PendingNotice>, u16> {
    if !matches!(
        event,
        "SessionStart"
            | "UserPromptSubmit"
            | "PreToolUse"
            | "PostToolUse"
            | "PermissionRequest"
            | "Notification"
            | "Stop"
            | "StopFailure"
            | "SessionEnd"
    ) {
        return Err(404);
    }
    let payload: HookPayload = serde_json::from_slice(body).map_err(|_| 400u16)?;
    if payload.session_id.trim().is_empty() || payload.session_id.len() > 100 {
        return Err(400);
    }
    let session_id = payload.session_id;
    let project = payload.cwd.as_deref().and_then(project_name);
    let tool = payload.tool_name.as_deref().and_then(safe_tool_name);
    let (state, detail, pending_kind) = match event {
        "SessionStart" => (SessionStateKind::Idle, "Sessão iniciada".into(), None),
        "UserPromptSubmit" => (SessionStateKind::Working, "Processando pedido".into(), None),
        "PreToolUse" => (
            SessionStateKind::Working,
            tool.map_or_else(
                || "Usando ferramenta".into(),
                |tool| format!("Usando {tool}"),
            ),
            None,
        ),
        "PostToolUse" => (
            SessionStateKind::Working,
            "Processando resultado".into(),
            None,
        ),
        "PermissionRequest" => (
            SessionStateKind::Waiting,
            "Precisa da sua permissão".into(),
            Some("Permissão"),
        ),
        "Notification" => match payload.notification_type.as_deref() {
            Some("permission_prompt") => (
                SessionStateKind::Waiting,
                "Precisa da sua permissão".into(),
                Some("Permissão"),
            ),
            Some("elicitation_dialog") => (
                SessionStateKind::Waiting,
                "Tem uma pergunta para você".into(),
                Some("Pergunta"),
            ),
            Some("idle_prompt") => (
                SessionStateKind::Waiting,
                "Esperando sua resposta".into(),
                None,
            ),
            _ => (SessionStateKind::Waiting, "Esperando você".into(), None),
        },
        "Stop" => (SessionStateKind::Waiting, "Terminou · sua vez".into(), None),
        "StopFailure" => (SessionStateKind::Waiting, "Parou por um erro".into(), None),
        "SessionEnd" => (SessionStateKind::Idle, String::new(), None),
        _ => unreachable!("event name is validated above"),
    };

    let mut monitor = monitor
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    monitor.last_event = Some(now);
    if event == "SessionEnd" {
        monitor.event_count = monitor.event_count.saturating_add(1);
        monitor.last_event = Some(now);
        monitor.sessions.remove(&session_id);
        return Ok(None);
    }
    if !monitor.sessions.contains_key(&session_id) && monitor.sessions.len() >= MAX_SESSIONS {
        return Err(413);
    }
    let project = project.or_else(|| {
        monitor
            .sessions
            .get(&session_id)
            .and_then(|session| session.project.clone())
    });
    monitor.last_event = Some(now);
    monitor.event_count = monitor.event_count.saturating_add(1);
    let was_pending = monitor
        .sessions
        .get(&session_id)
        .is_some_and(|session| session.pending_kind.is_some());
    let notice = (!was_pending)
        .then(|| {
            pending_kind.map(|kind| PendingNotice {
                project: project.clone().unwrap_or_else(|| "sessão".into()),
                kind,
            })
        })
        .flatten();
    monitor.sessions.insert(
        session_id,
        SessionState {
            state,
            at: now,
            detail,
            pending_kind,
            project,
        },
    );
    Ok(notice)
}

fn project_name(path: &str) -> Option<String> {
    let name = path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()?;
    let clean: String = name
        .chars()
        .filter(|character| !character.is_control())
        .take(32)
        .collect();
    (!clean.is_empty()).then_some(clean)
}

fn safe_tool_name(value: &str) -> Option<String> {
    let mut clean: String = value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '_')
        .take(24)
        .collect();
    if clean.starts_with("mcp__") {
        clean = "MCP".into();
    }
    (!clean.is_empty()).then_some(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn monitor() -> Arc<Mutex<SessionMonitor>> {
        Arc::new(Mutex::new(SessionMonitor::default()))
    }

    #[test]
    fn permission_and_question_events_are_pending_without_retaining_payload_text() {
        let monitor = monitor();
        let now = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let payload = json!({
            "session_id": "session-secret",
            "cwd": "C:\\work\\demo-project",
            "prompt": "private prompt text",
            "permission_request": "private tool arguments"
        });
        let notice = apply_event(
            &monitor,
            "PermissionRequest",
            payload.to_string().as_bytes(),
            now,
        )
        .unwrap()
        .expect("the first pending transition should notify");
        assert_eq!(notice.project, "demo-project");
        assert_eq!(notice.kind, "Permissão");
        assert!(apply_event(
            &monitor,
            "Notification",
            &json!({ "session_id": "session-secret", "notification_type": "permission_prompt" }).to_string().into_bytes(),
            now + Duration::from_secs(1),
        )
        .unwrap()
        .is_none());
        let hooks = ClaudeHooks {
            sessions: monitor,
            notify_pending: Arc::new(AtomicBool::new(true)),
            sound_on_attention: Arc::new(AtomicBool::new(false)),
            listener_error: None,
        };
        let pending = hooks.pending_sessions(now);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].project, "demo-project");
        assert_eq!(pending[0].kind, "Permissão");
        let activity = hooks.activity(now);
        assert_eq!(activity.state, "waiting");
        assert!(activity.detail.contains("permissão"));
        assert!(activity.detail.contains("demo-project (Permissão)"));
        assert!(!activity.detail.contains("private"));
        assert!(!activity.detail.contains("session-secret"));
    }

    #[test]
    fn working_events_keep_only_a_short_project_and_safe_tool_name() {
        let monitor = monitor();
        let now = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let payload = json!({
            "session_id": "session-one",
            "cwd": "/home/user/work/quotadesk", // leak-scan:allow
            "tool_name": "mcp__private-server__search",
            "prompt": "never retain this"
        });
        let _ = apply_event(&monitor, "PreToolUse", payload.to_string().as_bytes(), now).unwrap();
        let hooks = ClaudeHooks {
            sessions: monitor,
            notify_pending: Arc::new(AtomicBool::new(true)),
            sound_on_attention: Arc::new(AtomicBool::new(false)),
            listener_error: None,
        };
        let activity = hooks.activity(now);
        assert_eq!(activity.state, "working");
        assert!(activity.detail.contains("Usando MCP"));
        assert!(!activity.detail.contains("/home/user"));
        assert!(!activity.detail.contains("never retain"));
    }

    #[test]
    fn pending_request_remains_visible_while_another_session_is_working() {
        let monitor = monitor();
        let now = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let permission = json!({
            "session_id": "waiting-session",
            "cwd": "C:\\work\\waiting-project"
        });
        let working = json!({
            "session_id": "working-session",
            "cwd": "C:\\work\\active-project"
        });
        let _ = apply_event(
            &monitor,
            "PermissionRequest",
            permission.to_string().as_bytes(),
            now,
        )
        .unwrap();
        let _ = apply_event(
            &monitor,
            "UserPromptSubmit",
            working.to_string().as_bytes(),
            now + Duration::from_secs(1),
        )
        .unwrap();

        let activity = ClaudeHooks {
            sessions: monitor,
            notify_pending: Arc::new(AtomicBool::new(true)),
            sound_on_attention: Arc::new(AtomicBool::new(false)),
            listener_error: None,
        }
        .activity(now + Duration::from_secs(1));
        assert_eq!(activity.state, "working");
        assert!(activity.detail.contains("waiting-project (Permissão)"));
    }

    #[test]
    fn idle_reminders_and_completed_turns_are_not_pending_questions() {
        let monitor = monitor();
        let now = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let idle = json!({ "session_id": "idle" });
        let _ = apply_event(
            &monitor,
            "Notification",
            &json!({ "session_id": "idle", "notification_type": "idle_prompt" })
                .to_string()
                .into_bytes(),
            now,
        )
        .unwrap();
        let _ = apply_event(&monitor, "Stop", &idle.to_string().into_bytes(), now).unwrap();
        let hooks = ClaudeHooks {
            sessions: monitor,
            notify_pending: Arc::new(AtomicBool::new(true)),
            sound_on_attention: Arc::new(AtomicBool::new(false)),
            listener_error: None,
        };
        let activity = hooks.activity(now);
        assert_eq!(activity.state, "waiting");
        assert!(!activity.detail.contains("aguardando você"));
    }

    #[test]
    fn session_end_removes_the_session_and_unknown_events_are_rejected() {
        let monitor = monitor();
        let now = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let payload = json!({ "session_id": "session-one" }).to_string();
        let _ = apply_event(&monitor, "UserPromptSubmit", payload.as_bytes(), now).unwrap();
        let _ = apply_event(&monitor, "SessionEnd", payload.as_bytes(), now).unwrap();
        assert_eq!(
            apply_event(&monitor, "UnknownEvent", payload.as_bytes(), now),
            Err(404)
        );
        let hooks = ClaudeHooks {
            sessions: monitor,
            notify_pending: Arc::new(AtomicBool::new(true)),
            sound_on_attention: Arc::new(AtomicBool::new(false)),
            listener_error: None,
        };
        assert_eq!(hooks.activity(now).state, "idle");
    }

    #[test]
    fn old_activity_expires_and_listener_conflicts_are_reported() {
        let session_state = monitor();
        let now = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let payload = json!({ "session_id": "session-one" }).to_string();
        let _ = apply_event(&session_state, "UserPromptSubmit", payload.as_bytes(), now).unwrap();
        let hooks = ClaudeHooks {
            sessions: session_state,
            notify_pending: Arc::new(AtomicBool::new(true)),
            sound_on_attention: Arc::new(AtomicBool::new(false)),
            listener_error: None,
        };
        assert_eq!(
            hooks
                .activity(now + WORKING_TIMEOUT + Duration::from_secs(1))
                .state,
            "waiting"
        );
        assert_eq!(
            hooks
                .activity(now + SESSION_FORGET + Duration::from_secs(1))
                .state,
            "idle"
        );

        let unavailable = ClaudeHooks {
            sessions: monitor(),
            notify_pending: Arc::new(AtomicBool::new(true)),
            sound_on_attention: Arc::new(AtomicBool::new(false)),
            listener_error: Some("porta ocupada".into()),
        };
        assert_eq!(unavailable.activity(now).state, "unknown");
        assert!(unavailable.activity(now).detail.contains("ocupada"));
    }

    #[test]
    fn loopback_http_accepts_hooks_and_rejects_browser_origins() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let sessions = monitor();

            for (session_id, origin, expected) in [
                ("valid-session", None, "200 OK"),
                ("browser-session", Some("https://example.invalid"), "404 Not Found"),
            ] {
                let mut client = TcpStream::connect(address).await.unwrap();
                let (server, peer) = listener.accept().await.unwrap();
                let body = json!({ "session_id": session_id }).to_string();
                let origin_header = origin
                    .map(|value| format!("Origin: {value}\r\n"))
                    .unwrap_or_default();
                let request = format!(
                    "POST /claude/UserPromptSubmit HTTP/1.1\r\nHost: 127.0.0.1:32871\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{origin_header}\r\n{body}",
                    body.len()
                );
                client.write_all(request.as_bytes()).await.unwrap();
                handle_connection(
                    server,
                    peer,
                    Arc::clone(&sessions),
                    Arc::new(AtomicBool::new(true)),
                    Arc::new(AtomicBool::new(false)),
                    None,
                )
                    .await
                    .unwrap();
                let mut response = Vec::new();
                client.read_to_end(&mut response).await.unwrap();
                let response = String::from_utf8(response).unwrap();
                assert!(response.starts_with(&format!("HTTP/1.1 {expected}")));
            }

            let activity = ClaudeHooks {
                sessions,
                notify_pending: Arc::new(AtomicBool::new(true)),
                sound_on_attention: Arc::new(AtomicBool::new(false)),
                listener_error: None,
            }
            .activity(SystemTime::now());
            assert_eq!(activity.state, "working");
        });
    }
}
