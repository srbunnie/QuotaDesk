use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PersonalPlan {
    Plus,
    Pro,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AccountWindow {
    pub remaining_percent: f64,
    pub resets_at: Option<i64>,
}

fn personal_plan(value: &Value) -> Option<PersonalPlan> {
    match value.as_str()? {
        "plus" => Some(PersonalPlan::Plus),
        "pro" => Some(PersonalPlan::Pro),
        _ => None,
    }
}

pub(crate) fn personal_login(reply: &Value) -> Option<(&str, PersonalPlan)> {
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
    Some((email, personal_plan(account.get("planType")?)?))
}

/// `None` when the limits belong to another plan or limit group. A window that is merely
/// absent stays `None` inside the array.
pub(crate) fn general_windows(
    reply: &Value,
    plan: PersonalPlan,
    observed_at: i64,
) -> Option<[Option<AccountWindow>; 2]> {
    let Some(result) = reply.get("result") else {
        return Some([None; 2]);
    };
    let bucket = match result.get("rateLimitsByLimitId") {
        Some(groups) if !groups.is_null() => groups.get("codex"),
        _ => result.get("rateLimits"),
    };
    let Some(bucket) = bucket else {
        return Some([None; 2]);
    };
    if bucket
        .get("limitId")
        .is_some_and(|id| !id.is_null() && id.as_str() != Some("codex"))
        || bucket
            .get("planType")
            .is_some_and(|value| !value.is_null() && personal_plan(value) != Some(plan))
    {
        return None;
    }

    let mut windows = [None; 2];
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
    let used = window.get("usedPercent")?.as_f64()?;
    if !(0.0..=100.0).contains(&used) {
        return None;
    }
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

    #[test]
    fn accepts_only_an_identifiable_personal_chatgpt_subscription() {
        let mut reply = json!({"result": {
            "requiresOpenaiAuth": true,
            "account": {"type": "chatgpt", "email": "person@example.com", "planType": "pro"}
        }});
        assert_eq!(
            personal_login(&reply),
            Some(("person@example.com", PersonalPlan::Pro))
        );
        reply["result"]["account"]["planType"] = json!("business");
        assert_eq!(personal_login(&reply), None);
        reply["result"]["account"]["planType"] = json!("plus");
        reply["result"]["account"]["type"] = json!("apiKey");
        assert_eq!(personal_login(&reply), None);
        reply["result"]["account"] = json!({"type": "chatgpt", "email": null, "planType": "plus"});
        assert_eq!(personal_login(&reply), None);
    }

    #[test]
    fn preserves_zero_and_keeps_an_absent_window_unknown() {
        let reply = json!({"result": {"rateLimitsByLimitId": {
            "codex": {"limitId": "codex", "planType": "plus",
                "primary": {"windowDurationMins": 300, "usedPercent": 100, "resetsAt": 200}},
            "another-model": {"secondary": {"windowDurationMins": 10080, "usedPercent": 10}}
        }}});
        assert_eq!(
            general_windows(&reply, PersonalPlan::Plus, 100),
            Some([
                Some(AccountWindow {
                    remaining_percent: 0.0,
                    resets_at: Some(200)
                }),
                None
            ]),
        );
        assert_eq!(general_windows(&reply, PersonalPlan::Pro, 100), None);
    }

    #[test]
    fn rejects_other_buckets_ambiguous_durations_and_resets_in_the_past() {
        let reply = json!({"result": {"rateLimits": {
            "limitId": "other",
            "primary": {"windowDurationMins": 300, "usedPercent": 20}
        }}});
        assert_eq!(general_windows(&reply, PersonalPlan::Pro, 100), None);

        let mut reply = json!({"result": {"rateLimits": {
            "limitId": "codex",
            "primary": {"windowDurationMins": 300, "usedPercent": 5, "resetsAt": 80},
            "secondary": {"windowDurationMins": 10080, "usedPercent": 20}
        }}});
        assert_eq!(
            general_windows(&reply, PersonalPlan::Pro, 100),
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
            general_windows(&reply, PersonalPlan::Pro, 100),
            Some([None; 2])
        );
    }
}
