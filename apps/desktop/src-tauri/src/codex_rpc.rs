use crate::codex_projection::{PersonalPlan, personal_login};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Whether the login behind a measurement is the one the owner opted in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Identity {
    /// The caller did not ask for a check; the reading serves the panel only.
    NotRequested,
    Verified(PersonalPlan),
    /// The check could not finish, so this reading cannot be attributed to anyone.
    Unconfirmed,
    /// The app-server answered with another login, plan or authentication method.
    Refused,
}

impl Identity {
    fn of(reply: &Value, verify: &dyn Fn(&str) -> bool) -> Self {
        if reply.get("error").is_some() || reply.get("result").is_none_or(Value::is_null) {
            return Self::Unconfirmed;
        }
        match personal_login(reply) {
            Some((email, plan)) if verify(email) => Self::Verified(plan),
            _ => Self::Refused,
        }
    }

    fn confirmed_by(self, after: Self) -> Self {
        match (self, after) {
            (Self::Refused, _) | (_, Self::Refused) => Self::Refused,
            (Self::Verified(before), Self::Verified(after)) if before == after => {
                Self::Verified(after)
            }
            (Self::Verified(_), Self::Verified(_)) => Self::Refused,
            _ => Self::Unconfirmed,
        }
    }
}

/// What one app-server session established so far. The caller owns it, so a refused login
/// or a complete reading survives a later error or timeout.
pub(crate) struct QuotaReading {
    pub value: Option<Value>,
    pub identity: Identity,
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
        }
    }
}

pub(crate) async fn exchange(
    mut input: impl AsyncWrite + Unpin,
    mut output: impl AsyncBufRead + Unpin,
    verify_email: Option<&(dyn Fn(&str) -> bool + Sync)>,
    reading: &mut QuotaReading,
) -> Result<(), String> {
    send(&mut input, json!({
        "method": "initialize", "id": 1,
        "params": { "clientInfo": { "name": "quotadesk", "title": "QuotaDesk", "version": "0.1.0" } }
    })).await?;
    let mut account_changed = false;
    require_result(read_reply(&mut output, 1, &mut account_changed).await?)?;
    send(&mut input, json!({ "method": "initialized" })).await?;

    let Some(verify) = verify_email else {
        send(
            &mut input,
            json!({"method": "account/rateLimits/read", "id": 2}),
        )
        .await?;
        reading.value = Some(require_result(
            read_reply(&mut output, 2, &mut account_changed).await?,
        )?);
        return Ok(());
    };

    let reply = read_account(&mut input, &mut output, 2, &mut account_changed).await?;
    let before = Identity::of(&reply, verify);
    if before == Identity::Refused {
        reading.identity = before;
    }
    account_changed = false;
    send(
        &mut input,
        json!({"method": "account/rateLimits/read", "id": 3}),
    )
    .await?;
    reading.value = Some(require_result(
        read_reply(&mut output, 3, &mut account_changed).await?,
    )?);
    if matches!(before, Identity::Verified(_)) {
        let reply = read_account(&mut input, &mut output, 4, &mut account_changed).await?;
        let identity = before.confirmed_by(Identity::of(&reply, verify));
        if identity == Identity::Refused || !account_changed {
            reading.identity = identity;
        }
    }
    Ok(())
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
        assert_eq!(reply.identity, Identity::Verified(PersonalPlan::Pro));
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
    fn a_workspace_plan_is_refused_even_for_the_same_email() {
        let mut workspace = account(2, "owner@example.com");
        workspace["result"]["account"]["planType"] = json!("team");
        let (reply, requests) = with_responses(
            &[
                json!({"id":1,"result":{}}),
                workspace,
                json!({"id": 3,"result":{"rateLimits":{}}}),
            ],
            true,
        );
        assert_eq!(reply.identity, Identity::Refused);
        assert_eq!(requests.len(), 4);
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
