use quotadesk_quota_reader::{
    Access, Measurement, Publisher, Route, Selection, State, read_projection,
};
use serde_json::Value;
use time::{Duration, OffsetDateTime};

#[test]
fn only_the_current_codex_binding_can_vouch_for_a_measurement() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().canonicalize().unwrap();
    let mut access = Access::new_local().unwrap();
    assert!(access.codex_binding().is_none());
    access.link_codex("person@example.com").unwrap();
    access.save(&directory).unwrap();
    let binding = access.codex_binding().unwrap();
    assert!(binding.matches_email(" PERSON@example.com "));
    assert!(!binding.matches_email("other@example.com"));

    let mut publisher = Publisher::new(directory.clone());
    let now = OffsetDateTime::now_utc();
    let measurement = Some(Measurement {
        source: None,
        remaining: 0.0,
        observed_at: now,
        reset_at: Some(now + Duration::seconds(60)),
        source_updated_at: None,
    });
    let route = |binding| Route::new("codex:local", State::Fresh, &[measurement, None], binding);
    let read = || {
        serde_json::to_value(
            read_projection(
                &directory,
                Selection::Routes(&["codex:local"]),
                OffsetDateTime::now_utc(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    publisher.publish(&[route(None)], now).unwrap();
    assert!(read()["routes"][0]["limits"][0]["remaining"].is_null());
    publisher.publish(&[route(Some(&binding))], now).unwrap();
    let projection = read();
    assert_eq!(projection["routes"][0]["account"], "confirmed");
    assert_eq!(
        projection["routes"][0]["limits"][0]["remaining"].as_f64(),
        Some(0.0)
    );
    assert_eq!(projection["routes"][0]["limits"][1]["state"], "unknown");
    assert!(!projection.to_string().contains("example.com"));

    access.link_codex("other@example.com").unwrap();
    access.save(&directory).unwrap();
    assert!(
        read()["routes"][0]["limits"]
            .as_array()
            .unwrap()
            .iter()
            .all(|limit: &Value| limit["remaining"].is_null())
    );
}
