use super::*;

fn desktop() -> App {
    let mut app = App::default();
    app.dispatch(json!({"kind":"init"}));
    app
}
fn snapshot(app: &mut App, jobs: V) -> Vec<V> {
    app.dispatch(
        json!({"kind":"snapshot","data":{"jobs":jobs,"settings":{"connections":32}},"dialog":""}),
    )
}
fn rows(ops: &[V]) -> &V {
    &ops.iter().find(|op| op[0] == "rows").unwrap()[1]
}
#[test]
fn queue_reuses_markup_and_recreates_filtered_rows() {
    let mut app = desktop();
    let jobs =
        json!([{"id":"a","name":"archive.zip","status":"done"},{"id":"b","status":"paused"}]);
    assert!(rows(&snapshot(&mut app, jobs.clone()))[0][2].is_string());
    assert!(rows(&snapshot(&mut app, jobs.clone()))[0][2].is_null());
    let paused = app.dispatch(json!({"kind":"filter","id":"paused"}));
    assert_eq!(rows(&paused).as_array().unwrap().len(), 1);
    let all = app.dispatch(json!({"kind":"filter","id":"all"}));
    assert!(rows(&all)[1][2].is_string());
    let mut updated = jobs;
    updated[0]["name"] = json!("renamed.zip");
    assert!(
        rows(&snapshot(&mut app, updated))[1][2]
            .as_str()
            .unwrap()
            .contains("renamed.zip")
    );
}
#[test]
fn data_never_creates_html_in_the_queue() {
    let mut app = desktop();
    let ops = snapshot(
        &mut app,
        json!([{"id":"1","name":"\"><svg onload=alert(1)>","status":"failed","error":"<a>&\""}]),
    );
    let html = rows(&ops)[0][2].as_str().unwrap();
    assert!(!html.contains("<svg onload"));
    assert!(!html.contains("<a>"));
    assert!(html.contains("&quot;&gt;&lt;svg"));
    assert!(html.contains("&lt;a&gt;&amp;&quot;"));
}
#[test]
fn action_routes_and_32_parts() {
    let mut app = desktop();
    let parts = vec![[7, 10]; 32];
    snapshot(
        &mut app,
        json!([{"id":"a","status":"downloading","parts":parts,"speed":1,"total":100}]),
    );
    let ops = app.dispatch(json!({"kind":"details","id":"a"}));
    let html = &ops.iter().find(|op| op[1] == "#parts").unwrap()[3];
    assert_eq!(html.as_str().unwrap().matches("<progress").count(), 32);
    assert_eq!(
        app.dispatch(json!({"kind":"quick","id":"a"}))[0][2]["request"]["action"],
        "pause"
    );
}
#[test]
fn retry_countdown_waits_for_user_activity_and_blocks_duplicate_installs() {
    let mut app = desktop();
    app.dispatch(json!({"kind":"snapshot","now":0,"data":{"update":{"phase":"ready"},"settings":{"autoUpdate":true}}}));
    app.dispatch(json!({"kind":"activity"}));
    for now in [59000, 60000, 118999, 119000, 120000] {
        let ops = app.dispatch(json!({"kind":"tick","now":now}));
        assert_eq!(ops.iter().any(|o| o[1] == "install_update"), now == 119000)
    }
}
#[test]
fn manual_review_does_not_start_a_second_copy() {
    let mut app = desktop();
    app.dispatch(json!({"kind":"snapshot","dialog":"","data":{"reviews":[{"id":"a","url":"https://example.com/kit.zip","browser":true}]}}));
    let event = json!({"kind":"newForm","value":"https://example.com/kit.zip","folder":"Downloads","paused":true});
    let ops = app.dispatch(event.clone());
    assert_eq!(ops[1][2]["request"]["action"], "accept");
    assert_eq!(ops[1][2]["request"]["id"], "a");
    assert!(app.dispatch(event.clone()).is_empty());
    app.dispatch(json!({"kind":"failed","id":"added"}));
    assert!(!app.dispatch(event).is_empty());
}
#[test]
fn explicit_saved_limit_survives_upgrade() {
    let mut app = desktop();
    for n in [1, 6, 8, 32] {
        app.dispatch(json!({"kind":"snapshot","data":{"settings":{"connections":n}}}));
        let ops = app.dispatch(json!({"kind":"settings"}));
        assert!(ops.contains(&json!(["set", "#connections", "value", n])));
    }
}

#[test]
fn large_download_does_not_predict_years_from_initial_bytes() {
    let mut app = desktop();
    let mut job = json!({"id":"large","status":"downloading","total":67001489817u64,"received":1741,"speed":325});
    let early = snapshot(&mut app, json!([job]));
    assert!(!rows(&early)[0][2].as_str().unwrap().contains(" left"));
    job["received"] = json!(1048576);
    job["speed"] = json!(10485760);
    let later = snapshot(&mut app, json!([job]));
    assert!(rows(&later)[0][2].as_str().unwrap().contains(" left"));
}
