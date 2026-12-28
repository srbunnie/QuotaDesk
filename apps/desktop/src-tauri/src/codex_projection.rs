use crate::codex::used_share;
use serde_json::Value;

/// The plan and the workspace of a ChatGPT login. One e-mail may have several, each with its
/// own limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Subscription {
    plan: String,
    workspace: Option<String>,
}

impl Subscription {
    /// Recent versions of the app-server say which workspace the limits belong to.
    pub fn owns(&self, limits: &Value) -> bool {
        self.workspace.is_some() && self.workspace.as_deref() == workspace_of(limits)
    }
}

fn workspace_of(limits: &Value) -> Option<&str> {
    limits.pointer("/result/accountId")?.as_str()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AccountWindow {
    pub remaining_percent: f64,
    pub resets_at: Option<i64>,
}

pub(crate) fn chatgpt_login(reply: &Value) -> Option<(&str, Subscription)> {
    let result = reply.get("result")?;
    let account = result.get("account")?;
    if result.get("requiresOpenaiAuth").and_then(Value::as_bool) != Some(true)
        || account.get("type").and_then(Value::as_str) != Some("chatgpt")
    {
        return None;
    }
    let email = account.get("email")?.as_str()?.trim();
    if !email.is_ascii() || !email.contains('@') {
        return None;
    }
    let plan = account.get("planType")?.as_str()?;
    let workspace = result.pointer("/workspaceRouting/chatgptAccountId");
    let subscription = Subscription {
        plan: plan.to_owned(),
        workspace: workspace.and_then(Value::as_str).map(str::to_owned),
    };
    Some((email, subscription))
}

/// The limits of the plan itself, apart from those of a single model.
fn general_bucket(reply: &Value) -> Option<&Value> {
    let result = reply.get("result")?;
    match result.get("rateLimitsByLimitId") {
        Some(groups) if !groups.is_null() => groups.get("codex"),
        _ => result.get("rateLimits"),
    }
}

/// The service refuses the usage of the plan although no window is spent, as when the workspace
/// reaches a limit of its own. Its schema says not to infer this from the percentages. A spent
/// window that has just renewed still explains the refusal.
pub(crate) fn refused_with_room(reply: &Value) -> bool {
    let has_room = |key| {
        let used = general_bucket(reply).and_then(|bucket| bucket.get(key)?.get("usedPercent"));
        used.and_then(Value::as_f64).is_none_or(|used| used < 100.0)
    };
    reply.pointer("/result/ordinaryUsageAllowed") == Some(&Value::Bool(false))
        && has_room("primary")
        && has_room("secondary")
}

/// `None` when the limits belong to another plan, workspace or limit group. A window that is
/// merely absent stays `None` inside the array.
pub(crate) fn general_windows(
    reply: &Value,
    login: &Subscription,
    observed_at: i64,
) -> Option<[Option<AccountWindow>; 2]> {
    let Some(bucket) = general_bucket(reply) else {
        return Some([None; 2]);
    };
    if bucket
        .get("limitId")
        .is_some_and(|id| !id.is_null() && id.as_str() != Some("codex"))
        || bucket
            .get("planType")
            .is_some_and(|value| !value.is_null() && value.as_str() != Some(&login.plan))
        || (login.workspace.is_some() && workspace_of(reply).is_some() && !login.owns(reply))
    {
        return None;
    }

    let mut windows = [None; 2];
    if refused_with_room(reply) {
        return Some(windows);
    }
    let mut seen = [false; 2];
    for key in ["primary", "secondary"] {
        let Some(window) = bucket.get(key) else {
            continue;
        };
        let index = match window.get("windowDurationMins").and_then(Value::as_u64) {
            Some(300) => 0,
            Some(10080) => 1,
            _ => continue,
        };
        windows[index] = if seen[index] {
            None
        } else {
            account_window(window, observed_at)
        };
        seen[index] = true;
    }
    Some(windows)
}

fn account_window(window: &Value, observed_at: i64) -> Option<AccountWindow> {
    let used = used_share(window.get("usedPercent")?.as_f64()?)?;
    let resets_at = match window.get("resetsAt") {
        Some(value) if !value.is_null() => {
            let reset = value.as_i64()?;
            time::OffsetDateTime::from_unix_timestamp(reset).ok()?;
            if reset <= observed_at {
                return None;
            }
            Some(reset)
        }
        _ => None,
    };
    Some(AccountWindow {
        remaining_percent: 100.0 - used,
        resets_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn login(plan: &str, workspace: Option<&str>) -> Subscription {
        Subscription {
            plan: plan.into(),
            workspace: workspace.map(str::to_owned),
        }
    }

    #[test]
    fn accepts_any_plan_of_an_identifiable_chatgpt_login() {
        let mut reply = json!({"result": {
            "requiresOpenaiAuth": true,
            "account": {"type": "chatgpt", "email": "person@example.com", "planType": "pro"}
        }});
        assert_eq!(
            chatgpt_login(&reply),
            Some(("person@example.com", login("pro", None)))
        );
        reply["result"]["account"]["planType"] = json!("team");
        reply["result"]["workspaceRouting"] = json!({"chatgptAccountId": "one"});
        assert_eq!(
            chatgpt_login(&reply),
            Some(("person@example.com", login("team", Some("one"))))
        );
        reply["result"]["account"]["type"] = json!("apiKey");
        assert_eq!(chatgpt_login(&reply), None);
        reply["result"]["account"] = json!({"type": "chatgpt", "email": null, "planType": "plus"});
        assert_eq!(chatgpt_login(&reply), None);
    }

    #[test]
    fn limits_of_another_workspace_are_not_of_this_login() {
        let mut reply = json!({"result": {"accountId": "one", "rateLimits": {
            "planType": "team", "primary": {"windowDurationMins": 300, "usedPercent": 20}
        }}});
        let read = |reply: &Value, workspace| {
            general_windows(reply, &login("team", workspace), 100).is_some()
        };
        assert!(read(&reply, Some("one")) && !read(&reply, Some("two")));
        assert!(login("team", Some("one")).owns(&reply) && !login("team", None).owns(&reply));
        // Versions that do not name the workspace keep the check by e-mail and plan.
        assert!(read(&reply, None));
        reply["result"]["accountId"] = json!(null);
        assert!(read(&reply, Some("one")) && !login("team", Some("one")).owns(&reply));
    }

    #[test]
    fn preserves_zero_and_keeps_an_absent_window_unknown() {
        let reply = json!({"result": {"rateLimitsByLimitId": {
            "codex": {"limitId": "codex", "planType": "plus",
                "primary": {"windowDurationMins": 300, "usedPercent": 100, "resetsAt": 200}},
            "another-model": {"secondary": {"windowDurationMins": 10080, "usedPercent": 10}}
        }}});
        assert_eq!(
            general_windows(&reply, &login("plus", None), 100),
            Some([
                Some(AccountWindow {
                    remaining_percent: 0.0,
                    resets_at: Some(200)
                }),
                None
            ]),
        );
        assert_eq!(general_windows(&reply, &login("pro", None), 100), None);
    }

    #[test]
    fn usage_refused_by_the_service_leaves_no_number_unless_a_window_is_spent() {
        let read = |allowed: Value, used: f64, now: i64| {
            let reply = json!({"result": {"ordinaryUsageAllowed": allowed, "rateLimits": {
                "primary": {"windowDurationMins": 300, "usedPercent": used, "resetsAt": 200},
                "secondary": {"windowDurationMins": 10080, "usedPercent": 10, "resetsAt": 900}
            }}});
            let windows = general_windows(&reply, &login("team", None), now).unwrap();
            windows.map(|window| window.map(|window| window.remaining_percent))
        };
        assert_eq!(read(json!(true), 20.0, 100), [Some(80.0), Some(90.0)]);
        assert_eq!(read(json!(null), 20.0, 100), [Some(80.0), Some(90.0)]);
        assert_eq!(read(json!(false), 20.0, 100), [None; 2]);
        assert_eq!(read(json!(false), 101.0, 100), [Some(0.0), Some(90.0)]);
        assert_eq!(read(json!(false), 100.0, 205), [None, Some(90.0)]);
        assert_eq!(read(json!(true), -1.0, 100), [None, Some(90.0)]);
    }

    #[test]
    fn rejects_other_buckets_ambiguous_durations_and_resets_in_the_past() {
        let reply = json!({"result": {"rateLimits": {
            "limitId": "other",
            "primary": {"windowDurationMins": 300, "usedPercent": 20}
        }}});
        assert_eq!(general_windows(&reply, &login("pro", None), 100), None);

        let mut reply = json!({"result": {"rateLimits": {
            "limitId": "codex",
            "primary": {"windowDurationMins": 300, "usedPercent": 5, "resetsAt": 80},
            "secondary": {"windowDurationMins": 10080, "usedPercent": 20}
        }}});
        assert_eq!(
            general_windows(&reply, &login("pro", None), 100),
            Some([
                None,
                Some(AccountWindow {
                    remaining_percent: 80.0,
                    resets_at: None
                })
            ]),
        );

        reply["result"]["rateLimits"]["primary"] =
            json!({"windowDurationMins": 10080, "usedPercent": 5});
        assert_eq!(
            general_windows(&reply, &login("pro", None), 100),
            Some([None; 2])
        );
    }
}
