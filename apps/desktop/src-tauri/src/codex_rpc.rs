use crate::codex_projection::{Subscription, chatgpt_login};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Whether the login behind a measurement is the one the owner opted in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Identity {
    /// The caller did not ask for a check; the reading serves the panel only.
    NotRequested,
    Verified(Subscription),
    /// The check could not finish, so this reading cannot be attributed to anyone.
    Unconfirmed,
    /// The app-server answered with another login, plan, workspace or authentication method.
    Refused,
}

impl Identity {
    fn of(reply: &Value, verify: &dyn Fn(&str) -> bool) -> Self {
        if reply.get("error").is_some() || reply.get("result").is_none_or(Value::is_null) {
            return Self::Unconfirmed;
        }
        match chatgpt_login(reply) {
            Some((email, subscription)) if verify(email) => Self::Verified(subscription),
            _ => Self::Refused,
        }
    }

    fn confirmed_by(self, after: Self) -> Self {
        match (self, after) {
            (Self::Verified(before), Self::Verified(after)) if before == after => {
                Self::Verified(after)
            }
            (Self::Refused, _) | (_, Self::Refused) | (Self::Verified(_), Self::Verified(_)) => {
                Self::Refused
            }
            _ => Self::Unconfirmed,
        }
    }
}

/// What one app-server session established so far. The caller owns it, so a refused login
/// or a complete reading survives a later error or timeout.
pub(crate) struct QuotaReading {
    pub value: Option<Value>,
    pub identity: Identity,
    /// The login changed while the limits were being read: they may be of either account. Set
    /// as soon as it is announced, so an interrupted session does not lose it.
    pub mixed: bool,
}

impl QuotaReading {
    pub fn new(checks_identity: bool) -> Self {
        Self {
            value: None,
            identity: if checks_identity {
                Identity::Unconfirmed
            } else {
                Identity::NotRequested
            },
            mixed: false,
        }
    }
}

pub(crate) async fn exchange(
    mut input: impl AsyncWrite + Unpin,
    mut output: impl AsyncBufRead + Unpin,
    verify_email: Option<&(dyn Fn(&str) -> bool + Sync)>,
    reading: &mut QuotaReading,
) -> Result<(), String> {
    initialize(&mut input, &mut output, &mut reading.mixed).await?;

    let Some(verify) = verify_email else {
        send(
            &mut input,
            json!({"method": "account/rateLimits/read", "id": 2}),
        )
        .await?;
        reading.value = Some(require_result(
            read_reply(&mut output, 2, &mut reading.mixed).await?,
        )?);
        return Ok(());
    };

    let reply = read_account(&mut input, &mut output, 2, &mut reading.mixed).await?;
    let before = Identity::of(&reply, verify);
    if before == Identity::Refused {
        reading.identity = Identity::Refused;
    }
    // Changes up to here are answered by the check just made.
    reading.mixed = false;
    send(
        &mut input,
        json!({"method": "account/rateLimits/read", "id": 3}),
    )
    .await?;
    reading.value = Some(require_result(
        read_reply(&mut output, 3, &mut reading.mixed).await?,
    )?);
    if matches!(before, Identity::Verified(_)) {
        let reply = read_account(&mut input, &mut output, 4, &mut reading.mixed).await?;
        let identity = before.confirmed_by(Identity::of(&reply, verify));
        reading.mixed = match (&identity, &reading.value) {
            (Identity::Refused, _) => true,
            // The app-server also announces a renewed token. The same login on both sides and
            // limits that name its workspace leave no doubt.
            (Identity::Verified(login), Some(limits)) => reading.mixed && !login.owns(limits),
            _ => reading.mixed,
        };
        if identity == Identity::Refused || !reading.mixed {
            reading.identity = identity;
        }
    }
    Ok(())
}

async fn initialize(
    input: &mut (impl AsyncWrite + Unpin),
    output: &mut (impl AsyncBufRead + Unpin),
    changed: &mut bool,
) -> Result<(), String> {
    send(input, json!({
        "method": "initialize", "id": 1,
        "params": { "clientInfo": { "name": "quotadesk", "title": "QuotaDesk", "version": "0.1.0" } }
    })).await?;
    require_result(read_reply(output, 1, changed).await?)?;
    send(input, json!({ "method": "initialized" })).await?;

    Ok(())
}

pub(crate) async fn account(
    mut input: impl AsyncWrite + Unpin,
    mut output: impl AsyncBufRead + Unpin,
) -> Result<Value, String> {
    let mut changed = false;
    initialize(&mut input, &mut output, &mut changed).await?;
    require_result(read_account(&mut input, &mut output, 2, &mut changed).await?)
}

async fn read_account(
    input: &mut (impl AsyncWrite + Unpin),
    output: &mut (impl AsyncBufRead + Unpin),
    id: i64,
    account_changed: &mut bool,
) -> Result<Value, String> {
    send(
        input,
        json!({"method":"account/read","id":id,"params":{"refreshToken":false}}),
    )
    .await?;
    read_reply(output, id, account_changed).await
}

fn require_result(reply: Value) -> Result<Value, String> {
    if reply.get("error").is_some() {
        return Err("Codex app-server returned an error".into());
    }
    Ok(reply)
}

async fn send(input: &mut (impl AsyncWrite + Unpin), message: Value) -> Result<(), String> {
    let mut line =
        serde_json::to_vec(&message).map_err(|_| "Codex app-server request failed".to_owned())?;
    line.push(b'\n');
    input
        .write_all(&line)
        .await
        .map_err(|_| "Codex app-server closed its input".to_owned())?;
    input
        .flush()
        .await
        .map_err(|_| "Codex app-server input flush failed".to_owned())
}

async fn read_reply(
    reader: &mut (impl AsyncBufRead + Unpin),
    wanted_id: i64,
    account_changed: &mut bool,
) -> Result<Value, String> {
    const MAX_LINE: u64 = 1_000_000;
    let mut line = zeroize::Zeroizing::new(String::new());
    loop {
        use zeroize::Zeroize;
        line.zeroize();
        let count = (&mut *reader)
            .take(MAX_LINE + 1)
            .read_line(&mut line)
            .await
            .map_err(|_| "Codex app-server response failed".to_owned())?;
        if count == 0 {
            return Err("Codex app-server closed its output".into());
        }
        if count as u64 > MAX_LINE {
            return Err("Codex app-server response exceeded the local limit".into());
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if message.get("method").and_then(Value::as_str) == Some("account/updated") {
            *account_changed = true;
        }
        if message.get("id").and_then(Value::as_i64) != Some(wanted_id) {
            continue;
        }
        return Ok(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use tokio::{io::BufReader, runtime::Builder};

    fn with_responses(replies: &[Value], opted_in: bool) -> (QuotaReading, Vec<Value>) {
        let input = replies
            .iter()
            .map(|value| format!("{value}\n"))
            .collect::<String>();
        let mut output = Vec::new();
        let identity = |email: &str| email == "owner@example.com";
        let verify = opted_in.then_some(&identity as &(dyn Fn(&str) -> bool + Sync));
        let mut reading = QuotaReading::new(opted_in);
        // The scripted output may end early; what was learned until then is what matters.
        let _ = Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(exchange(
                &mut output,
                BufReader::new(Cursor::new(input)),
                verify,
                &mut reading,
            ));
        let requests = std::str::from_utf8(&output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        (reading, requests)
    }

    fn account(id: u32, email: &str) -> Value {
        json!({"id":id, "result":{"requiresOpenaiAuth":true, "account":{
            "type":"chatgpt", "email":email, "planType":"pro"
        }}})
    }

    #[test]
    fn default_read_preserves_the_original_rpc_surface() {
        let (reply, requests) = with_responses(
            &[
                json!({"id": 1,"result": {}}),
                json!({"id": 2,"result": {"rateLimits":{}}}),
            ],
            false,
        );
        assert_eq!(reply.identity, Identity::NotRequested);
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[2]["method"], "account/rateLimits/read");
    }

    #[test]
    fn verifies_identity_on_the_same_rpc_process_before_and_after_the_measurement() {
        let (reply, requests) = with_responses(
            &[
                json!({"id": 1,"result":{}}),
                account(2, "owner@example.com"),
                json!({"id": 3,"result":{"rateLimits":{}}}),
                account(4, "owner@example.com"),
            ],
            true,
        );
        assert_eq!(reply.value.as_ref().unwrap()["id"], 3);
        assert!(matches!(reply.identity, Identity::Verified(_)));
        assert_eq!(requests[2]["method"], "account/read");
        assert_eq!(requests[2]["params"]["refreshToken"], false);
        assert_eq!(requests[3]["method"], "account/rateLimits/read");
        assert_eq!(requests[4]["method"], "account/read");
    }

    #[test]
    fn refuses_to_export_when_the_login_changes_during_the_read() {
        let common = [json!({"id":1,"result":{}}), account(2, "owner@example.com")];
        let quota = json!({"id": 3,"result":{"rateLimits":{}}});
        let (reply, _) = with_responses(
            &[
                common[0].clone(),
                common[1].clone(),
                quota.clone(),
                account(4, "other@example.com"),
            ],
            true,
        );
        assert_eq!(reply.value.as_ref().unwrap()["id"], 3);
        assert_eq!(reply.identity, Identity::Refused);
        assert!(reply.mixed);
        let (reply, _) = with_responses(
            &[
                common[0].clone(),
                common[1].clone(),
                json!({"method":"account/updated"}),
                quota,
                account(4, "owner@example.com"),
            ],
            true,
        );
        assert_eq!(reply.value.as_ref().unwrap()["id"], 3);
        assert_eq!(reply.identity, Identity::Unconfirmed);
        assert!(reply.mixed);
        // Without the opt-in, the announcement is the only sign.
        for announced in [true, false] {
            let mut replies = vec![json!({"id":1,"result":{}})];
            replies.extend(announced.then(|| json!({"method":"account/updated"})));
            replies.push(json!({"id": 2,"result":{"rateLimits":{}}}));
            assert_eq!(with_responses(&replies, false).0.mixed, announced);
        }
    }

    #[test]
    fn an_interrupted_second_check_keeps_the_reading_but_not_its_owner() {
        let (reply, _) = with_responses(
            &[
                json!({"id":1,"result":{}}),
                account(2, "owner@example.com"),
                json!({"id": 3,"result":{"rateLimits":{}}}),
            ],
            true,
        );
        assert_eq!(reply.value.as_ref().unwrap()["id"], 3);
        assert_eq!(reply.identity, Identity::Unconfirmed);
    }

    #[test]
    fn an_announced_change_survives_an_interrupted_confirmation() {
        let replies = [
            json!({"id":1,"result":{}}),
            account(2, "owner@example.com"),
            json!({"id": 3,"result":{"rateLimits":{}}}),
            json!({"method":"account/updated"}),
        ];
        // The process closed its output right after the announcement.
        let (reading, _) = with_responses(&replies, true);
        assert!(reading.value.is_some() && reading.mixed);
        assert_eq!(reading.identity, Identity::Unconfirmed);

        // It stayed open without answering until the time limit.
        let text: String = replies.iter().map(|reply| format!("{reply}\n")).collect();
        let mut reading = QuotaReading::new(true);
        let verify = |email: &str| email == "owner@example.com";
        Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let (mut server, output) = tokio::io::duplex(4096);
                server.write_all(text.as_bytes()).await.unwrap();
                let session = exchange(
                    tokio::io::sink(),
                    BufReader::new(output),
                    Some(&verify),
                    &mut reading,
                );
                let limit = std::time::Duration::from_millis(50);
                assert!(tokio::time::timeout(limit, session).await.is_err());
            });
        assert!(reading.value.is_some() && reading.mixed);
    }

    #[test]
    fn a_refused_login_is_remembered_when_the_reading_fails() {
        let quota_failures = [
            vec![json!({"id": 3, "error": {"code": -32600, "message": "auth required"}})],
            vec![], // the app-server closed its output
        ];
        for failure in quota_failures {
            let mut replies = vec![json!({"id":1,"result":{}}), account(2, "other@example.com")];
            replies.extend(failure);
            let (reading, _) = with_responses(&replies, true);
            assert!(reading.value.is_none());
            assert_eq!(reading.identity, Identity::Refused);
        }
    }

    #[test]
    fn an_error_with_a_null_result_is_not_another_login() {
        let reply = json!({"id": 2, "result": null, "error": {"code": -32000}});
        assert_eq!(Identity::of(&reply, &|_| true), Identity::Unconfirmed);
    }

    #[test]
    fn the_same_email_in_another_workspace_is_another_login() {
        let member = |id, workspace: &str| {
            let mut reply = account(id, "owner@example.com");
            reply["result"]["account"]["planType"] = json!("team");
            reply["result"]["workspaceRouting"] = json!({"chatgptAccountId": workspace});
            reply
        };
        let read = |announced: bool, limits: &str, after: &str| {
            let mut replies = vec![json!({"id":1,"result":{}}), member(2, "one")];
            replies.extend(announced.then(|| json!({"method":"account/updated"})));
            replies.push(json!({"id": 3,"result":{"rateLimits":{}, "accountId": limits}}));
            replies.push(member(4, after));
            with_responses(&replies, true).0
        };
        for announced in [false, true] {
            let reading = read(announced, "one", "one");
            assert!(matches!(reading.identity, Identity::Verified(_)) && !reading.mixed);
            let reading = read(announced, "one", "two");
            assert!(reading.identity == Identity::Refused && reading.mixed);
        }
        // Announced, and the limits are of neither side: they may be of a login in between.
        assert!(read(true, "two", "one").mixed);
    }

    #[test]
    fn unsupported_account_read_does_not_remove_the_dashboard_data() {
        let (reply, requests) = with_responses(
            &[
                json!({"id": 1,"result":{}}),
                json!({"id": 2,"error":{"code":-32601,"message":"method unavailable"}}),
                json!({"id": 3,"result":{"rateLimits":{}}}),
            ],
            true,
        );
        assert_eq!(reply.value.as_ref().unwrap()["id"], 3);
        assert_eq!(reply.identity, Identity::Unconfirmed);
        assert_eq!(requests.len(), 4);
    }
}
