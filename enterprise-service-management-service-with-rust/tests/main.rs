//! End-to-end tests through the real router against Postgres. `#[ignore]`d: they need `AXA_TEST_DB_URL`.

// Each test is a story read top to bottom.
#![allow(clippy::too_many_lines)]

use axa::{
    AppContext, Environment,
    config::{Config, Defaults},
};
use axa_test::{paseto::TestKeys, postgres::TestDatabase};
use axum_test::TestServer;
use enterprise_service_management::{MIGRATOR, app, auth::Auth, db, jobs, oidc};
use serde_json::{Value, json};

struct World {
    server: TestServer,
    context: AppContext,
    database: TestDatabase,
    keys: TestKeys,
}

async fn world() -> World {
    world_in(Environment::Test).await
}

async fn world_in(environment: Environment) -> World {
    let database = TestDatabase::new(&MIGRATOR).await.unwrap();
    let defaults = Defaults {
        database: "esm",
        ..Defaults::default()
    };
    let config = Config::from_lookup(&Environment::Test, &defaults, |_| None).unwrap();
    let ctx = AppContext::new(environment, database.pool.clone(), config);
    let keys = TestKeys::new();
    let verifier = keys.verifier("authentication-service", "main-x-service");
    let server = TestServer::new(app::router(&ctx, verifier).unwrap());
    World {
        server,
        context: ctx,
        database,
        keys,
    }
}

impl World {
    fn context(&self) -> AppContext {
        self.context.clone()
    }

    /// A bearer value for `sub` in `tenant`; `attrs` are `name=value`.
    fn who(&self, sub: &str, tenant: &str, attrs: &[&str]) -> String {
        let mut token = self
            .keys
            .token("authentication-service", "main-x-service")
            .subject(sub);
        let mut map = std::collections::BTreeMap::from([("tenant", vec![tenant])]);
        map.entry("access").or_default().push("write");
        for (name, value) in attrs.iter().filter_map(|a| a.split_once('=')) {
            map.entry(name).or_default().push(value);
        }
        for (name, values) in map {
            token = token.attr(name, values);
        }
        token.bearer()
    }

    async fn get(&self, who: &str, path: &str) -> (u16, Value) {
        answer(&self.server.get(path).add_header("authorization", who).await)
    }

    async fn post(&self, who: &str, path: &str, body: Value) -> (u16, Value) {
        answer(
            &self
                .server
                .post(path)
                .add_header("authorization", who)
                .json(&body)
                .await,
        )
    }

    async fn ok(&self, who: &str, path: &str, body: Value) -> Value {
        let (status, value) = self.post(who, path, body).await;
        assert!(status < 300, "{path}: {status} {value}");
        value
    }

    /// HR (restricted) and IT, an onboarding workflow and its catalogue item, and an SLA.
    async fn set_up(&self, tenant: &str) {
        let admin = self.who("admin", tenant, &["access=admin"]);
        for (key, restricted) in [("hr", true), ("it", false)] {
            self.ok(
                &admin,
                "/api/departments",
                json!({"key": key, "name": key, "restricted": restricted}),
            )
            .await;
        }
        self.ok(&admin, "/api/workflows", json!({"key": "onboard", "name": "Onboarding", "steps": [
            {"key": "approve", "title": "Approve", "department": "hr", "kind": "approval"},
            {"key": "laptop", "title": "Laptop", "department": "it", "depends_on": ["approve"], "due_hours": 8},
            {"key": "welcome", "title": "Welcome", "department": "hr", "depends_on": ["laptop"]},
        ]})).await;
        self.ok(
            &admin,
            "/api/catalogue",
            json!({"key": "new-starter", "name": "New starter", "department": "hr",
            "workflow_key": "onboard", "form": [
            {"key": "name", "label": "Name", "kind": "text", "required": true}]}),
        )
        .await;
        let (status, value) = answer(&self.server.put("/api/sla-policies").add_header("authorization", admin)
            .json(&json!({"department": "hr", "priority": "normal", "response_minutes": 60, "resolve_minutes": 120})).await);
        assert_eq!(status, 200, "{value}");
    }
}

fn answer(response: &axum_test::TestResponse) -> (u16, Value) {
    let status = response.status_code().as_u16();
    (
        status,
        serde_json::from_str(&response.text()).unwrap_or(Value::Null),
    )
}

/// An administrator who is also in HR: only a member of a restricted department reads who did what
/// on its cases in the audit log.
fn hr_member(w: &World) -> String {
    w.who("root", "acme", &["access=admin", "dept=hr"])
}

/// The production HTTP client, additionally allowed to reach a stand-in on loopback.
fn loopback_client() -> axa::http_client::Client {
    let loopback = axa::http_client::Net::new([127, 0, 0, 1].into(), 32).unwrap();
    axa::http_client::Client::builder()
        .allow_nets([loopback])
        .max_redirects(0)
        .build()
        .unwrap()
}

/// Sends a JSON `PATCH` or `PUT` and gives the answer.
async fn send_json(w: &World, method: &str, who: &str, path: &str, body: Value) -> (u16, Value) {
    let request = match method {
        "PUT" => w.server.put(path),
        _ => w.server.patch(path),
    };
    answer(&request.add_header("authorization", who).json(&body).await)
}

/// The first column of every row of `query`, run as tenant `acme`.
async fn column(w: &World, query: &'static str) -> Vec<Value> {
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    let rows = sqlx::query_scalar(query).fetch_all(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    rows
}

/// Runs one statement as tenant `acme`.
async fn execute(w: &World, query: &'static str) {
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query(query).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

/// Serves `app` on loopback and gives its base URL.
async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// An IT catalogue item and a case raised from it.
async fn it_case(w: &World, key: &str, extra: Value) -> String {
    let admin = w.who("ada", "acme", &["access=admin"]);
    let mut item = json!({"key": key, "name": key, "department": "it"});
    item.as_object_mut()
        .unwrap()
        .extend(extra.as_object().cloned().unwrap_or_default());
    w.post(&admin, "/api/catalogue", item).await;
    let made = w
        .ok(
            &w.who("bob", "acme", &[]),
            "/api/requests",
            json!({"catalogue_key": key, "subject": key}),
        )
        .await;
    made["id"].as_str().unwrap().to_owned()
}

/// A stand-in AI provider that answers every request with `reply`.
async fn provider(reply: std::sync::Arc<std::sync::Mutex<Value>>) -> String {
    let app = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move || {
            let reply = reply.lock().unwrap().clone();
            async move { axum::Json(reply) }
        }),
    );
    format!("{}/v1/chat/completions", serve(app).await)
}

/// Turns the tenant's AI policy on.
async fn enable_ai(w: &World, provider_url: &str) -> (u16, Value) {
    let admin = w.who("ada", "acme", &["access=admin"]);
    send_json(
        w,
        "PUT",
        &admin,
        "/api/ai/policy",
        json!({
            "enabled": true, "provider_url": provider_url, "model": "m",
            "allowed_tools": ["set_priority", "assign_case"]
        }),
    )
    .await
}

/// Proposes an AI action on a case as `who` and has a second IT agent approve it, giving the
/// approval's answer.
async fn approve(w: &World, who: &str, case: &str, tool: &str, arguments: Value) -> (u16, Value) {
    let actions = format!("/api/cases/{case}/ai/actions");
    let proposed = w
        .ok(who, &actions, json!({"tool": tool, "arguments": arguments}))
        .await;
    let id = proposed["id"].as_str().unwrap();
    let second = w.who("ivy", "acme", &["dept=it"]);
    w.post(
        &second,
        &format!("{actions}/{id}/decide"),
        json!({"decision": "approve"}),
    )
    .await
}

fn agent(department: &str) -> enterprise_service_management::auth::Caller {
    enterprise_service_management::auth::Caller {
        sub: "ian".to_owned(),
        tenant: "acme".to_owned(),
        departments: [department.to_owned()].into_iter().collect(),
        admin: false,
        service: false,
    }
}

/// Allow-lists a partner that envelopes can be pushed to.
async fn add_peer(w: &World, key: &str) {
    let admin = w.who("ada", "acme", &["access=admin"]);
    let (status, body) = w
        .post(
            &admin,
            "/api/federation/peers",
            json!({"peer_key": key, "name": key,
            "remote_tenant": "north", "default_catalogue_key": "new-starter",
            "endpoint_url": "https://partner.example.org/api/federation/inbound"}),
        )
        .await;
    assert_eq!(status, 201, "{body}");
}

/// A stand-in for the parts of Microsoft Graph the mail worker uses. Like Graph, it refuses a
/// reply that is not MIME; it also refuses one whose text contains `REFUSE`.
#[derive(Clone, Default)]
struct Graph {
    unread: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    marked: std::sync::Arc<std::sync::Mutex<Vec<(String, Value)>>>,
    sent: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    refused: std::sync::Arc<std::sync::Mutex<usize>>,
}

impl Graph {
    fn deliver(&self, id: &str, sender: &str, raw: String) {
        let message = (id.to_owned(), sender.to_owned(), raw);
        self.unread.lock().unwrap().push(message);
    }

    async fn start(&self) -> enterprise_service_management::mail_worker::GraphMailConfig {
        use axum::{extract::Path, http::HeaderMap, http::StatusCode, routing};
        let (list, raw, mark, send) = (self.clone(), self.clone(), self.clone(), self.clone());
        let app = axum::Router::new()
            .route(
                "/users/{mailbox}/mailFolders/Inbox/messages",
                routing::get(move || async move {
                    let value: Vec<Value> = list.unread.lock().unwrap().iter()
                        .map(|(id, from, _)| json!({"id": id, "from": {"emailAddress": {"address": from}}}))
                        .collect();
                    axum::Json(json!({"value": value}))
                }),
            )
            .route(
                "/users/{mailbox}/messages/{id}/$value",
                routing::get(move |Path((_, id)): Path<(String, String)>| async move {
                    raw.unread.lock().unwrap().iter()
                        .find(|m| m.0 == id)
                        .map_or_else(String::new, |m| m.2.clone())
                }),
            )
            .route(
                "/users/{mailbox}/messages/{id}",
                routing::patch(move |Path((_, id)): Path<(String, String)>, axum::Json(body): axum::Json<Value>| async move {
                    mark.unread.lock().unwrap().retain(|m| m.0 != id);
                    mark.marked.lock().unwrap().push((id, body));
                }),
            )
            .route(
                "/users/{mailbox}/sendMail",
                routing::post(move |headers: HeaderMap, body: String| async move {
                    use base64::Engine as _;
                    let mime = headers.get("content-type").is_some_and(|v| v == "text/plain")
                        .then(|| base64::engine::general_purpose::STANDARD.decode(body).ok())
                        .flatten()
                        .and_then(|bytes| String::from_utf8(bytes).ok());
                    match mime {
                        None => StatusCode::BAD_REQUEST,
                        Some(mime) if base64_decode(mime.split_once("\r\n\r\n").map_or("", |p| p.1.trim()))
                            .contains("REFUSE") => {
                            *send.refused.lock().unwrap() += 1;
                            StatusCode::BAD_REQUEST
                        }
                        Some(mime) => {
                            send.sent.lock().unwrap().push(mime);
                            StatusCode::ACCEPTED
                        }
                    }
                }),
            );
        enterprise_service_management::mail_worker::GraphMailConfig {
            tenant: "acme".to_owned(),
            mailbox: "desk@example.org".to_owned(),
            catalogue_key: "it-mail".to_owned(),
            gateway_id: "graph-worker".to_owned(),
            api_base: serve(app).await,
            bearer_token: "test-graph-token".to_owned(),
        }
    }
}

/// An inbound message as Exchange Online would hand it over, with `results` as its first
/// headers.
fn inbound_mail(id: &str, sender: &str, results: &str) -> String {
    format!(
        "{results}From: {sender}\r\nTo: desk@example.org\r\nSubject: {id}\r\nMessage-ID: <{id}@example.org>\r\n\r\nPlease help.\r\n"
    )
}

fn dmarc(verdict: &str, domain: &str) -> String {
    format!(
        "Authentication-Results: spf=pass (sender IP is 192.0.2.1) smtp.mailfrom={domain};\r\n dkim=pass (signature was verified) header.d={domain};dmarc={verdict} action=none\r\n header.from={domain};compauth=pass reason=100\r\n"
    )
}

/// The catalogue item mail opens, and a provisioned sender.
async fn set_up_mail(w: &World) {
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-mail", "name": "IT Support", "department": "it"}),
    )
    .await;
    w.ok(
        &admin,
        "/scim/v2/Users",
        json!({"userName": "bob", "emails": [{"value": "bob@example.org"}]}),
    )
    .await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_a_warm_transfer_publishes_the_change_to_waiting() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    w.ok(
        &admin,
        "/api/webhooks",
        json!({"url": "https://hooks.example.org/x", "events": ["case.status_changed"]}),
    )
    .await;
    add_peer(&w, "partner").await;
    let case = it_case(&w, "shared", json!({})).await;
    let federate = format!("/api/cases/{case}/federate");
    // Already shared with the same partner, then handed over to it.
    for mode in ["co_own", "warm_transfer"] {
        let (status, body) = w
            .post(&it, &federate, json!({"peer_key": "partner", "mode": mode}))
            .await;
        assert_eq!(status, 201, "{body}");
    }

    let published = column(
        &w,
        "SELECT payload FROM outbox WHERE kind = 'case.status_changed'",
    )
    .await;
    assert_eq!(published, [json!({"case_id": case, "status": "waiting"})]);
    let history = column(
        &w,
        "SELECT to_jsonb(status) FROM case_events WHERE status = 'waiting'",
    )
    .await;
    assert_eq!(history.len(), 1);

    // The partner hears of the handover last, so it is not undone by the status update.
    let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    for _ in 0..4 {
        let seen = bodies.clone();
        jobs::deliver_federation_events_with(&w.database.pool, "acme", move |item| {
            seen.lock()
                .unwrap()
                .push(serde_json::from_str(&item.body).unwrap());
            async { Ok(jobs::FederationAck::default()) }
        })
        .await
        .unwrap();
    }
    let sent: Vec<(Value, Value)> = bodies
        .lock()
        .unwrap()
        .iter()
        .map(|b| (b["mode"].clone(), b["status"].clone()))
        .collect();
    assert_eq!(
        sent,
        [
            (json!("co_own"), json!("new")),
            (json!("co_own"), json!("waiting")),
            (json!("warm_transfer"), json!("new")),
        ]
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_an_approved_ai_comment_is_an_ordinary_comment() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let policy = json!({
        "enabled": true, "provider_url": "https://provider.example.org/v1/chat/completions",
        "model": "m", "allowed_tools": ["comment_draft"]
    });
    assert_eq!(
        send_json(&w, "PUT", &admin, "/api/ai/policy", policy)
            .await
            .0,
        200
    );
    let case = it_case(&w, "it-help", json!({})).await;

    let note = json!({"body": "@bob please check"});
    assert_eq!(approve(&w, &it, &case, "comment_draft", note).await.0, 200);
    let mentioned = column(
        &w,
        "SELECT to_jsonb(assignee) FROM notifications WHERE kind = 'case.mentioned'",
    )
    .await;
    assert_eq!(mentioned, [json!("bob")]);
    let audited = "SELECT detail FROM audit_log WHERE action = 'case.commented'";
    assert_eq!(column(&w, audited).await, [json!({"internal": true})]);
    let responded = "SELECT to_jsonb(first_response_at IS NOT NULL) FROM cases";
    assert_eq!(
        column(&w, responded).await,
        [json!(false)],
        "an internal note answers nobody"
    );

    let reply = json!({"body": "We are on it.", "internal": false});
    assert_eq!(approve(&w, &it, &case, "comment_draft", reply).await.0, 200);
    assert_eq!(column(&w, responded).await, [json!(true)]);
    assert_eq!(column(&w, audited).await.len(), 2);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_a_webhook_is_delivered_signed_and_never_to_a_private_address() {
    use axum::{http::HeaderMap, routing};
    use base64::Engine as _;
    use hmac::{Hmac, KeyInit as _, Mac as _};

    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(HeaderMap, String)>::new()));
    let sink = received.clone();
    let app = axum::Router::new().route(
        "/hook",
        routing::post(move |headers: HeaderMap, body: String| async move {
            sink.lock().unwrap().push((headers, body));
        }),
    );
    // A receiver that is listening: only the address check stands between it and the event.
    let hook = w
        .ok(
            &admin,
            "/api/webhooks",
            json!({"url": format!("{}/hook", serve(app).await), "events": ["case.created"]}),
        )
        .await;
    it_case(&w, "it-help", json!({})).await;

    jobs::deliver(&w.database.pool, "acme", false)
        .await
        .unwrap();
    assert!(
        received.lock().unwrap().is_empty(),
        "loopback must be refused"
    );

    execute(
        &w,
        "UPDATE outbox SET next_attempt_at = now() - interval '1 minute'",
    )
    .await;
    jobs::deliver_with(&w.database.pool, "acme", &loopback_client())
        .await
        .unwrap();
    let got = received.lock().unwrap().clone();
    assert_eq!(got.len(), 1);
    let (headers, body) = &got[0];
    let header = |name: &str| headers[name].to_str().unwrap().to_owned();
    let secret = hook["secret"]
        .as_str()
        .unwrap()
        .strip_prefix("whsec_")
        .unwrap();
    let engine = base64::engine::general_purpose::STANDARD;
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(&engine.decode(secret).unwrap()).unwrap();
    mac.update(
        format!(
            "{}.{}.{body}",
            header("webhook-id"),
            header("webhook-timestamp")
        )
        .as_bytes(),
    );
    let expected = format!("v1,{}", engine.encode(mac.finalize().into_bytes()));
    assert_eq!(header("webhook-signature"), expected);
    assert!(body.contains("case.created"), "{body}");
    let delivered = column(&w, "SELECT to_jsonb(delivered_at IS NOT NULL) FROM outbox").await;
    assert_eq!(delivered, [json!(true)]);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_cut_off_and_empty_ai_replies_are_not_passed_off_as_finished() {
    use enterprise_service_management::routes::ai::assist;

    let w = world().await;
    w.set_up("acme").await;
    let case: uuid::Uuid = it_case(&w, "it-help", json!({})).await.parse().unwrap();
    let reply = std::sync::Arc::new(std::sync::Mutex::new(Value::Null));
    assert_eq!(enable_ai(&w, &provider(reply.clone()).await).await.0, 200);

    let ask = async |content: Value, finish: &str| {
        *reply.lock().unwrap() =
            json!({"choices": [{"message": {"content": content}, "finish_reason": finish}]});
        assist(
            &w.database.pool,
            &agent("it"),
            case,
            "summary",
            &loopback_client(),
        )
        .await
    };
    let whole = ask(json!("All of it."), "stop").await.unwrap();
    assert_eq!(whole["truncated"], false, "{whole}");
    let cut = ask(json!("Only the"), "length").await.unwrap();
    assert_eq!(cut["truncated"], true, "{cut}");
    assert_eq!(cut["output"], "Only the");
    for (content, finish) in [
        (json!(""), "length"),
        (Value::Null, "stop"),
        (json!("  \n"), "stop"),
    ] {
        let empty = ask(content, finish).await;
        assert!(empty.is_err(), "an empty reply is an error: {empty:?}");
    }
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_production_sends_case_text_to_an_ai_provider_over_https_only() {
    let w = world_in(Environment::Production).await;
    w.set_up("acme").await;
    let case = it_case(&w, "it-help", json!({})).await;
    let (status, body) = enable_ai(&w, "http://llm.example.org/v1").await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(enable_ai(&w, "https://llm.example.org/v1").await.0, 200);
    // A policy stored before this rule is refused when it is used.
    execute(
        &w,
        "UPDATE ai_policies SET provider_url = 'http://llm.example.org/v1'",
    )
    .await;
    let (status, body) = w
        .post(
            &w.who("ian", "acme", &["dept=it"]),
            &format!("/api/cases/{case}/ai/assist"),
            json!({"mode": "summary"}),
        )
        .await;
    assert_eq!(status, 422, "{body}");
    assert!(body.to_string().contains("https"), "{body}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_an_approved_ai_change_follows_the_rules_of_a_patch() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    for (priority, minutes) in [("urgent", 20), ("normal", 1200)] {
        let policy = json!({"department": "it", "priority": priority,
            "response_minutes": minutes, "resolve_minutes": minutes});
        assert_eq!(
            send_json(&w, "PUT", &admin, "/api/sla-policies", policy)
                .await
                .0,
            200
        );
    }
    let case = it_case(&w, "it-help", json!({})).await;
    assert_eq!(enable_ai(&w, "https://llm.example.org/v1").await.0, 200);
    let path = format!("/api/cases/{case}");

    let (status, body) = approve(
        &w,
        &it,
        &case,
        "set_priority",
        json!({"priority": "urgent"}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let seen = w.get(&it, &path).await.1;
    let time = |k: &str| {
        seen[k]
            .as_str()
            .unwrap()
            .parse::<jiff::Timestamp>()
            .unwrap()
    };
    assert_eq!(
        time("resolve_due")
            .duration_since(time("created_at"))
            .as_secs(),
        20 * 60,
        "{seen}"
    );
    let (status, body) = approve(&w, &it, &case, "assign_case", json!({"assignee": "ian"})).await;
    assert_eq!(status, 200, "{body}");
    let actions = column(&w, "SELECT to_jsonb(action) FROM audit_log ORDER BY seq").await;
    for action in ["case.priority_changed", "case.assigned"] {
        assert!(actions.contains(&json!(action)), "{action}: {actions:?}");
    }

    let resolve = json!({"status": "resolved"});
    assert_eq!(send_json(&w, "PATCH", &it, &path, resolve).await.0, 200);
    let (status, body) = approve(&w, &it, &case, "set_priority", json!({"priority": "low"})).await;
    assert_eq!(status, 422, "a finished case keeps its priority: {body}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_the_ai_policy_audit_records_where_case_text_goes() {
    let w = world().await;
    w.set_up("acme").await;
    for url in [
        "https://user:hidden@one.example.org/v1?key=hidden",
        "https://two.example.org/v1",
        "https://two.example.org/v1",
    ] {
        assert_eq!(enable_ai(&w, url).await.0, 200);
    }
    let details = column(
        &w,
        "SELECT detail FROM audit_log WHERE action = 'ai.policy_updated' ORDER BY seq",
    )
    .await;
    let urls: Vec<_> = details.iter().map(|d| d["provider_url"].clone()).collect();
    assert_eq!(
        urls,
        [
            json!("https://one.example.org/v1"),
            json!("https://two.example.org/v1"),
            json!("https://two.example.org/v1")
        ]
    );
    let changed: Vec<_> = details
        .iter()
        .map(|d| d["provider_url_changed"].clone())
        .collect();
    assert_eq!(changed, [json!(true), json!(true), json!(false)]);
    assert!(!format!("{details:?}").contains("hidden"));
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_nobody_approves_their_own_ai_proposal() {
    let w = world().await;
    w.set_up("acme").await;
    let it = w.who("ian", "acme", &["dept=it"]);
    let case = it_case(&w, "it-help", json!({})).await;
    assert_eq!(enable_ai(&w, "https://llm.example.org/v1").await.0, 200);
    let actions = format!("/api/cases/{case}/ai/actions");
    let proposal = json!({"tool": "set_priority", "arguments": {"priority": "high"}});

    let own = w.ok(&it, &actions, proposal.clone()).await;
    let decide = format!("{actions}/{}/decide", own["id"].as_str().unwrap());
    let (status, body) = w.post(&it, &decide, json!({"decision": "approve"})).await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(
        w.get(&it, &format!("/api/cases/{case}")).await.1["priority"],
        "normal"
    );
    // Withdrawing one's own proposal is allowed.
    assert_eq!(
        w.post(&it, &decide, json!({"decision": "reject"})).await.0,
        200
    );

    let (status, body) = approve(&w, &it, &case, "set_priority", json!({"priority": "high"})).await;
    assert_eq!(status, 200, "{body}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_one_failing_schedule_does_not_stop_the_others() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    for (key, due) in [
        ("gone", "2020-01-01T00:00:00Z"),
        ("kept", "2020-01-02T00:00:00Z"),
    ] {
        w.ok(
            &admin,
            "/api/catalogue",
            json!({"key": key, "name": key, "department": "it"}),
        )
        .await;
        w.ok(
            &admin,
            "/api/schedules",
            json!({"catalogue_key": key, "subject": key,
            "requester": "bob", "interval_days": 7, "next_run_at": due}),
        )
        .await;
    }
    let removed = w
        .server
        .delete("/api/catalogue/gone")
        .add_header("authorization", &admin)
        .await;
    assert!(removed.status_code().is_success(), "{}", removed.text());

    let run = w.ok(&admin, "/api/schedules/run", json!({})).await;
    assert_eq!(run, json!({"triggered": 1, "failed": 1}));
    assert_eq!(
        column(&w, "SELECT to_jsonb(subject) FROM cases").await,
        [json!("kept")]
    );
    let paused = column(
        &w,
        "SELECT to_jsonb(active) FROM scheduled_requests WHERE catalogue_key = 'gone'",
    )
    .await;
    assert_eq!(paused, [json!(false)]);
    let failures = column(
        &w,
        "SELECT detail FROM audit_log WHERE action = 'schedule.failed'",
    )
    .await;
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0]["reason"], "no catalogue item 'gone'");
    let again = w.ok(&admin, "/api/schedules/run", json!({})).await;
    assert_eq!(again, json!({"triggered": 0, "failed": 0}));
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_a_failed_mcp_case_creation_leaves_no_half_case() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "broken", "name": "Broken", "department": "it"}),
    )
    .await;
    execute(
        &w,
        "UPDATE catalogue_items SET workflow_key = 'ghost' WHERE key = 'broken'",
    )
    .await;
    let answer = w
        .ok(
            &w.who("bob", "acme", &[]),
            "/api/mcp",
            json!({"jsonrpc": "2.0", "id": 1,
            "method": "tools/call", "params": {"name": "create_case",
            "arguments": {"catalogue_key": "broken", "subject": "Half"}}}),
        )
        .await;
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    assert_eq!(
        column(&w, "SELECT to_jsonb(number) FROM cases").await,
        Vec::<Value>::new()
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_finishing_the_last_task_does_not_skip_the_critical_hazard_note() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    w.ok(
        &admin,
        "/api/workflows",
        json!({"key": "fix", "name": "Fix", "steps": [
        {"key": "work", "title": "Work", "department": "it"}]}),
    )
    .await;
    let case = it_case(
        &w,
        "outage",
        json!({"kind": "incident", "workflow_key": "fix"}),
    )
    .await;
    let path = format!("/api/cases/{case}");
    let hazard = json!({"likelihood": 5, "severity": 5});
    assert_eq!(
        send_json(&w, "PUT", &it, &format!("{path}/hazard"), hazard)
            .await
            .0,
        200
    );

    let (status, body) = w
        .post(
            &it,
            &format!("{path}/tasks/work"),
            json!({"decision": "done"}),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(w.get(&it, &path).await.1["status"], "in_progress");
    let bare = json!({"status": "resolved"});
    assert_eq!(send_json(&w, "PATCH", &it, &path, bare).await.0, 422);
    let noted = json!({"status": "resolved", "resolution_note": "Isolated the supply."});
    assert_eq!(send_json(&w, "PATCH", &it, &path, noted).await.0, 200);

    // A broadcast may not resolve a critical child without its own note either.
    let problem = it_case(&w, "cause", json!({"kind": "problem"})).await;
    let child = it_case(&w, "effect", json!({"kind": "incident"})).await;
    let hazard = json!({"likelihood": 4, "severity": 4});
    let child_path = format!("/api/cases/{child}");
    assert_eq!(
        send_json(&w, "PUT", &it, &format!("{child_path}/hazard"), hazard)
            .await
            .0,
        200
    );
    w.ok(
        &w.who("ada", "acme", &["access=admin", "dept=it"]),
        &format!("/api/cases/{problem}/links"),
        json!({"to": child, "relation": "relates_to"}),
    )
    .await;
    let sent = w
        .ok(
            &it,
            &format!("/api/cases/{problem}/broadcast"),
            json!({"body": "Fixed.", "resolve_children": true}),
        )
        .await;
    assert_eq!(sent["children_resolved"], 0, "{sent}");
    assert_eq!(w.get(&it, &child_path).await.1["status"], "new");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_a_merged_case_stays_closed() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    w.ok(
        &admin,
        "/api/workflows",
        json!({"key": "fix", "name": "Fix", "steps": [
        {"key": "work", "title": "Work", "department": "it"}]}),
    )
    .await;
    let source = it_case(&w, "first", json!({"workflow_key": "fix"})).await;
    let target = it_case(&w, "second", json!({"workflow_key": "fix"})).await;
    let path = format!("/api/cases/{source}");
    w.ok(
        &it,
        &format!("{path}/merge"),
        json!({"target_case_id": target}),
    )
    .await;
    let (status, body) = w
        .post(
            &it,
            &format!("{path}/tasks/work"),
            json!({"decision": "done"}),
        )
        .await;
    assert_eq!(status, 422, "{body}");
    let seen = w.get(&it, &path).await.1;
    assert_eq!(seen["status"], "closed");
    assert_eq!(seen["tasks"][0]["state"], "skipped");

    // A duplicate merged before tasks were skipped still stays closed when one is finished.
    execute(
        &w,
        "UPDATE tasks SET state = 'ready' WHERE state = 'skipped'",
    )
    .await;
    let done = json!({"decision": "done"});
    assert_eq!(
        w.post(&it, &format!("{path}/tasks/work"), done).await.0,
        200
    );
    assert_eq!(w.get(&it, &path).await.1["status"], "closed");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_webhooks_hear_of_merges_and_of_reopening_by_email() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let gateway = w.who("mail", "acme", &["svc=true"]);
    w.ok(
        &admin,
        "/api/webhooks",
        json!({"url": "https://hooks.example.org/h", "events": ["case.status_changed"]}),
    )
    .await;
    w.ok(
        &admin,
        "/scim/v2/Users",
        json!({"userName": "bob", "emails": [{"value": "bob@example.org"}]}),
    )
    .await;
    let source = it_case(&w, "first", json!({})).await;
    let target = it_case(&w, "second", json!({})).await;
    w.ok(
        &it,
        &format!("/api/cases/{source}/merge"),
        json!({"target_case_id": target}),
    )
    .await;

    let mail = async |raw: String| {
        answer(
            &w.server
                .post("/api/channels/email/raw?catalogue_key=first")
                .add_header("authorization", &gateway)
                .add_header("x-esm-sender", "bob@example.org")
                .bytes(raw.into())
                .content_type("message/rfc822")
                .await,
        )
    };
    let head = "From: bob@example.org\r\nSubject: Help\r\n";
    let (status, made) = mail(format!("Message-ID: <a@example.org>\r\n{head}\r\nBroken")).await;
    assert_eq!(status, 200, "{made}");
    let path = format!("/api/cases/{}", made["id"].as_str().unwrap());
    let resolve = json!({"status": "resolved"});
    assert_eq!(send_json(&w, "PATCH", &it, &path, resolve).await.0, 200);
    let reply = format!(
        "Message-ID: <b@example.org>\r\nIn-Reply-To: <a@example.org>\r\n{head}\r\nIt is still broken"
    );
    assert_eq!(mail(reply).await.0, 200);
    assert_eq!(w.get(&it, &path).await.1["status"], "in_progress");

    let events = column(
        &w,
        "SELECT payload FROM outbox WHERE kind = 'case.status_changed'",
    )
    .await;
    assert!(
        events.contains(&json!({"case_id": source, "status": "closed"})),
        "{events:?}"
    );
    assert!(
        events.contains(&json!({"case_id": made["id"], "status": "in_progress"})),
        "{events:?}"
    );
    let history = column(
        &w,
        "SELECT to_jsonb(status) FROM case_events e WHERE e.case_id = (SELECT case_id FROM case_mail LIMIT 1) ORDER BY id",
    )
    .await;
    assert_eq!(
        history,
        [json!("new"), json!("resolved"), json!("in_progress")]
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_a_federated_case_sends_later_status_changes_in_order() {
    let w = world().await;
    w.set_up("acme").await;
    let it = w.who("ian", "acme", &["dept=it"]);
    let case = it_case(&w, "shared", json!({})).await;
    add_peer(&w, "north").await;
    let path = format!("/api/cases/{case}");
    let (status, body) = w
        .post(
            &it,
            &format!("{path}/federate"),
            json!({"peer_key": "north", "mode": "co_own"}),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    let started = json!({"status": "in_progress"});
    assert_eq!(send_json(&w, "PATCH", &it, &path, started).await.0, 200);
    let queued = column(
        &w,
        "SELECT payload_raw::jsonb FROM federation_outbox ORDER BY created_at",
    )
    .await;
    assert_eq!(queued.len(), 2, "{queued:?}");
    assert_eq!(queued[1]["status"], "in_progress");
    assert_eq!(queued[1]["public_note"], Value::Null);

    // A later state never overtakes an earlier one that has still to arrive.
    let mut tried = Vec::new();
    jobs::deliver_federation_events_with(&w.database.pool, "acme", |item| {
        tried.push(item.body.clone());
        async { Err("partner down".into()) }
    })
    .await
    .unwrap();
    assert_eq!(tried.len(), 1, "{tried:?}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_graph_mail_failures_are_recorded_bounded_and_do_not_block_the_rest() {
    use enterprise_service_management::mail_worker::sync;

    let w = world().await;
    set_up_mail(&w).await;
    let it = w.who("ian", "acme", &["dept=it"]);
    let graph = Graph::default();
    let cfg = graph.start().await;
    let pass = dmarc("pass", "example.org");
    graph.deliver(
        "stranger",
        "who@example.org",
        inbound_mail("stranger", "who@example.org", &pass),
    );
    graph.deliver(
        "bob-1",
        "bob@example.org",
        inbound_mail("bob-1", "bob@example.org", &pass),
    );
    let cycle = async || {
        sync(&w.database.pool, &cfg, &loopback_client())
            .await
            .unwrap()
    };

    assert_eq!(cycle().await.ingested, 1);
    assert!(
        graph.unread.lock().unwrap().is_empty(),
        "a refused message must not stay queued"
    );
    let refused = graph
        .marked
        .lock()
        .unwrap()
        .iter()
        .find(|m| m.0 == "stranger")
        .unwrap()
        .1
        .clone();
    assert_eq!(refused["categories"], json!(["ESM refused"]));

    let (_, cases) = w.get(&it, "/api/cases").await;
    let case = format!("/api/cases/{}", cases[0]["id"].as_str().unwrap());
    for body in ["REFUSE this one", "Second reply"] {
        w.ok(
            &it,
            &format!("{case}/comments"),
            json!({"body": body, "email_reply": true}),
        )
        .await;
    }
    assert_eq!(
        cycle().await.sent,
        1,
        "one refusal must not hold back the next reply"
    );
    let mime = graph.sent.lock().unwrap()[0].clone();
    for header in [
        "In-Reply-To: <bob-1@example.org>",
        "References: <bob-1@example.org>",
        "Auto-Submitted: auto-generated",
        "Message-ID: <",
        "To: bob@example.org",
    ] {
        assert!(mime.contains(header), "{header}: {mime}");
    }
    for _ in 0..6 {
        execute(
            &w,
            "UPDATE case_mail SET claimed_until = now() - interval '1 minute' \
            WHERE claimed_until IS NOT NULL",
        )
        .await;
        assert_eq!(cycle().await.sent, 0);
    }
    assert_eq!(*graph.refused.lock().unwrap(), 5, "attempts are bounded");
    let failed = column(
        &w,
        "SELECT detail FROM audit_log WHERE action = 'email.delivery_failed'",
    )
    .await;
    assert_eq!(failed.len(), 1, "{failed:?}");

    // A reply that was given up does not hold the case against erasure for ever.
    let owner = w.who("owner", "acme", &["access=admin", "dept=it"]);
    let cancel = json!({"status": "cancelled"});
    assert_eq!(send_json(&w, "PATCH", &owner, &case, cancel).await.0, 200);
    let number = cases[0]["number"].clone();
    let (status, body) = w
        .post(&owner, &format!("{case}/erase"), json!({"number": number}))
        .await;
    assert_eq!(status, 200, "{body}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_graph_mail_without_a_dmarc_pass_opens_nothing() {
    use enterprise_service_management::mail_worker::sync;

    let w = world().await;
    set_up_mail(&w).await;
    let graph = Graph::default();
    let cfg = graph.start().await;
    let fail = dmarc("fail", "example.org");
    let pass = dmarc("pass", "example.org");
    for (id, results) in [
        ("none", String::new()),
        ("failed", fail.clone()),
        // A pass the sender wrote sits below the verdict the receiving server added.
        ("forged", format!("{fail}{pass}")),
        ("elsewhere", dmarc("pass", "other.example")),
        ("genuine", pass.clone()),
    ] {
        graph.deliver(
            id,
            "bob@example.org",
            inbound_mail(id, "bob@example.org", &results),
        );
    }
    let done = sync(&w.database.pool, &cfg, &loopback_client())
        .await
        .unwrap();
    assert_eq!(done.ingested, 1);
    assert_eq!(
        column(&w, "SELECT to_jsonb(subject) FROM cases").await,
        [json!("genuine")]
    );
    assert!(graph.unread.lock().unwrap().is_empty());
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_an_abandoned_webhook_event_is_audited() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    w.ok(
        &admin,
        "/api/webhooks",
        json!({"url": "http://127.0.0.1:9/x", "events": ["case.created"]}),
    )
    .await;
    it_case(&w, "it-help", json!({})).await;
    execute(
        &w,
        "UPDATE outbox SET attempts = 9, next_attempt_at = now() - interval '1 minute'",
    )
    .await;
    jobs::deliver(&w.database.pool, "acme", false)
        .await
        .unwrap();
    let entries = column(
        &w,
        "SELECT detail FROM audit_log WHERE action = 'webhook.delivery_failed'",
    )
    .await;
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0]["attempts"], 10);
    assert_eq!(entries[0]["kind"], "case.created");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_a_secret_that_cannot_be_opened_does_not_abort_the_batch() {
    let w = world().await;
    w.set_up("acme").await;
    let it = w.who("ian", "acme", &["dept=it"]);
    let case = it_case(&w, "shared", json!({})).await;
    for peer in ["broken", "sound"] {
        add_peer(&w, peer).await;
        let (status, body) = w
            .post(
                &it,
                &format!("/api/cases/{case}/federate"),
                json!({"peer_key": peer, "mode": "co_own"}),
            )
            .await;
        assert_eq!(status, 201, "{body}");
    }
    execute(
        &w,
        "UPDATE federation_peers SET secret = 'enc:v1:AAAA' WHERE peer_key = 'broken'",
    )
    .await;
    execute(
        &w,
        "UPDATE federation_outbox SET next_attempt_at = now() - interval '1 hour' \
        WHERE peer_id = (SELECT id FROM federation_peers WHERE peer_key = 'broken')",
    )
    .await;
    let sent = jobs::deliver_federation_events_with(&w.database.pool, "acme", |_| async {
        Ok(jobs::FederationAck::default())
    })
    .await;
    assert_eq!(sent.ok(), Some(1));
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_the_case_list_filters_by_assignee() {
    let w = world().await;
    w.set_up("acme").await;
    let it = w.who("ian", "acme", &["dept=it"]);
    let mine = it_case(&w, "first", json!({})).await;
    it_case(&w, "second", json!({})).await;
    let assign = json!({"assignee": "ian"});
    let path = format!("/api/cases/{mine}");
    assert_eq!(send_json(&w, "PATCH", &it, &path, assign).await.0, 200);
    let ids = |rows: Value| -> Vec<Value> {
        rows.as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].clone())
            .collect()
    };
    assert_eq!(
        ids(w.get(&it, "/api/cases?assigned=true").await.1),
        [json!(mine)]
    );
    assert_eq!(ids(w.get(&it, "/api/cases").await.1).len(), 2);
    let other = w.who("ivy", "acme", &["dept=it"]);
    assert!(ids(w.get(&other, "/api/cases?assigned=true").await.1).is_empty());
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_no_full_text_index_is_kept_that_row_security_keeps_the_service_from_using() {
    let w = world().await;
    let indexes = column(
        &w,
        "SELECT to_jsonb(indexname) FROM pg_indexes WHERE schemaname = 'public' \
         AND indexdef LIKE '%to_tsvector%'",
    )
    .await;
    assert!(indexes.is_empty(), "{indexes:?}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_fix_an_ai_draft_from_a_restricted_case_is_tied_to_it() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let second = w.who("hugo", "acme", &["dept=hr", "access=admin"]);
    let policy = json!({
        "enabled": true, "provider_url": "http://provider.example.org/v1/chat/completions",
        "model": "m", "allow_restricted": true, "allowed_tools": ["draft_kb"]
    });
    assert_eq!(
        send_json(&w, "PUT", &admin, "/api/ai/policy", policy)
            .await
            .0,
        200
    );
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "hr-query", "name": "HR", "department": "hr"}),
    )
    .await;
    let made = w
        .ok(
            &w.who("bob", "acme", &[]),
            "/api/requests",
            json!({"catalogue_key": "hr-query", "subject": "SECRETSUBJECT"}),
        )
        .await;
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    let actions = format!("{case}/ai/actions");
    let arguments = json!({"title": "Draft", "body": "SECRETBODY"});
    let proposed = w
        .ok(
            &hr,
            &actions,
            json!({"tool": "draft_kb", "arguments": arguments}),
        )
        .await;
    let decide = format!("{actions}/{}/decide", proposed["id"].as_str().unwrap());
    w.ok(&second, &decide, json!({"decision": "approve"})).await;

    let source = column(
        &w,
        "SELECT to_jsonb(source_case_id) FROM knowledge_articles",
    )
    .await;
    assert_eq!(source, [made["id"].clone()]);
    let all = "/api/knowledge?all=true";
    let outside = w.get(&admin, all).await.1.to_string();
    assert!(!outside.contains("SECRET"), "{outside}");

    // Erasing the case erases the draft.
    let closed = json!({"status": "cancelled"});
    assert_eq!(send_json(&w, "PATCH", &hr, &case, closed).await.0, 200);
    let number = json!({"number": made["number"]});
    let (status, body) = w.post(&second, &format!("{case}/erase"), number).await;
    assert_eq!(status, 200, "{body}");
    let left = w.get(&hr, all).await.1.to_string();
    assert!(!left.contains("SECRET"), "{left}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn onboarding_crosses_departments_and_stays_private() {
    let w = world().await;
    w.set_up("acme").await;
    let manager = w.who("mo", "acme", &[]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let admin = w.who("admin", "acme", &["access=admin"]);
    let stranger = w.who("sam", "acme", &[]);

    let (status, bad) = w
        .post(
            &manager,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "form": {}}),
        )
        .await;
    assert_eq!(status, 422, "{bad}");
    let made = w
        .ok(
            &manager,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "Ada starts",
        "form": {"name": "Ada"}}),
        )
        .await;
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());

    // HR is restricted: neither a stranger nor an administrator learns that the case exists.
    for who in [&stranger, &admin] {
        assert_eq!(w.get(who, &case).await.0, 404);
    }
    // IT has a task, so sees its own task and the heading only.
    let (status, seen) = w.get(&it, &case).await;
    assert_eq!(status, 200);
    assert_eq!(seen["subject"], "New starter");
    assert!(seen["form_data"].is_null() && seen["requester"].is_null());
    assert_eq!(seen["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(
        w.get(&it, "/api/cases").await.1[0]["subject"],
        "New starter"
    );

    // A link from an open IT case to this one is not shown to someone who cannot see this one.
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "fault", "name": "Fault", "department": "it", "kind": "incident"}),
    )
    .await;
    let fault = w
        .ok(
            &stranger,
            "/api/requests",
            json!({"catalogue_key": "fault"}),
        )
        .await;
    let fault = format!("/api/cases/{}", fault["id"].as_str().unwrap());
    let both = w.who("bea", "acme", &["dept=hr", "dept=it"]);
    w.ok(
        &both,
        &format!("{fault}/links"),
        json!({"to": made["id"], "relation": "relates_to"}),
    )
    .await;
    assert_eq!(
        w.get(&both, &fault).await.1["links"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let link = w.get(&both, &fault).await.1["links"][0].clone();
    assert!(
        link["from_number"].as_i64() > link["to_number"].as_i64(),
        "{link}"
    );
    assert_eq!(w.get(&stranger, &fault).await.1["links"], json!([]));

    // IT's task waits for the approval; nobody else may give it.
    assert_eq!(
        w.post(
            &it,
            &format!("{case}/tasks/laptop"),
            json!({"decision": "done"})
        )
        .await
        .0,
        422
    );
    assert_eq!(
        w.post(
            &it,
            &format!("{case}/tasks/approve"),
            json!({"decision": "approve"})
        )
        .await
        .0,
        403
    );
    w.ok(
        &hr,
        &format!("{case}/tasks/approve"),
        json!({"decision": "approve"}),
    )
    .await;
    let tasks = w.get(&it, "/api/tasks").await.1;
    assert_eq!(tasks[0]["key"], "laptop");
    assert!(tasks[0]["due_at"].is_string());
    w.ok(
        &it,
        &format!("{case}/tasks/laptop"),
        json!({"decision": "done"}),
    )
    .await;
    w.ok(
        &hr,
        &format!("{case}/tasks/welcome"),
        json!({"decision": "done"}),
    )
    .await;

    let (_, done) = w.get(&manager, &case).await;
    assert_eq!(done["status"], "resolved");
    assert!(done["resolve_due"].is_string() && done["first_response_at"].is_string());

    // The chain holds, the reads of a restricted case are in it, and it cannot be rewritten.
    let (_, log) = w.get(&hr_member(&w), "/api/audit").await;
    assert!(
        log.as_array()
            .unwrap()
            .iter()
            .any(|e| e["action"] == "case.read" && e["actor"] == "ian")
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    assert!(
        sqlx::query("UPDATE audit_log SET actor = 'x'")
            .execute(&mut *tx)
            .await
            .is_err()
    );
    drop(tx);
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    assert!(
        sqlx::query("UPDATE cases SET form_data = '{}'")
            .execute(&mut *tx)
            .await
            .is_err()
    );
    drop(tx);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_removed_webhook_is_gone_for_its_own_tenant_only() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let other = w.who("gus", "globex", &["access=admin"]);
    let staff = w.who("hana", "acme", &["dept=hr"]);
    let made = w
        .ok(
            &admin,
            "/api/webhooks",
            json!({"url": "https://hooks.example.org/esm", "events": ["case.created"]}),
        )
        .await;
    let path = format!("/api/webhooks/{}", made["id"].as_str().unwrap());
    let remove = |who: &str| {
        w.server
            .delete(&path)
            .add_header("authorization", who.to_owned())
    };
    assert_eq!(remove(&staff).await.status_code().as_u16(), 403);
    assert_eq!(remove(&other).await.status_code().as_u16(), 404);
    assert_eq!(remove(&admin).await.status_code().as_u16(), 200);
    assert_eq!(remove(&admin).await.status_code().as_u16(), 404);
    assert_eq!(w.get(&admin, "/api/webhooks").await.1, json!([]));
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn an_inactive_catalogue_item_is_listed_only_for_administrators_who_ask() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let staff = w.who("hana", "acme", &["dept=hr"]);
    let item =
        |active: bool| json!({"key": "old", "name": "Old", "department": "hr", "active": active});
    w.ok(&admin, "/api/catalogue", item(false)).await;
    let has = |list: &Value| list.as_array().unwrap().iter().any(|i| i["key"] == "old");
    assert!(!has(&w.get(&admin, "/api/catalogue").await.1));
    assert!(has(&w.get(&admin, "/api/catalogue?all=true").await.1));
    assert_eq!(w.get(&staff, "/api/catalogue?all=true").await.0, 403);
    let request = json!({"catalogue_key": "old"});
    assert_eq!(
        w.post(&staff, "/api/requests", request.clone()).await.0,
        422
    );
    w.ok(&admin, "/api/catalogue", item(true)).await;
    assert!(has(&w.get(&staff, "/api/catalogue").await.1));
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_department_key_is_used_once_and_never_overwritten() {
    let w = world().await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let dept = |key: &str, name: &str| json!({"key": key, "name": name, "restricted": false});
    w.ok(&admin, "/api/departments", dept(" hr ", "People"))
        .await;
    assert_eq!(
        w.post(&admin, "/api/departments", dept("hr", "Other"))
            .await
            .0,
        422
    );
    let (_, listed) = w.get(&admin, "/api/departments").await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["key"], "hr");
    assert_eq!(listed[0]["name"], "People");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn an_asset_tag_is_registered_once() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let laptop = |tag: &str| json!({"tag": tag, "name": "Laptop", "kind": "laptop", "owner": " "});
    w.ok(&admin, "/api/assets", laptop(" LT-1 ")).await;
    assert_eq!(w.post(&admin, "/api/assets", laptop("LT-1")).await.0, 422);
    assert_eq!(w.post(&admin, "/api/assets", laptop("  ")).await.0, 422);
    let (_, listed) = w.get(&admin, "/api/assets").await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["tag"], "LT-1");
    assert_eq!(listed[0]["owner"], Value::Null);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn the_case_list_is_read_in_pages() {
    let w = world().await;
    w.set_up("acme").await;
    let asker = w.who("bo", "acme", &[]);
    for name in ["Al", "Bea", "Cy"] {
        w.ok(
            &asker,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "form": {"name": name}}),
        )
        .await;
    }
    let numbers = async |query: &str| {
        let (status, listed) = w.get(&asker, &format!("/api/cases{query}")).await;
        assert_eq!(status, 200, "{listed}");
        listed
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["number"].as_i64().unwrap())
            .collect::<Vec<_>>()
    };
    let all = numbers("").await;
    assert_eq!(all.len(), 3);
    assert_eq!(numbers("?limit=2").await, all[..2]);
    assert_eq!(numbers("?limit=2&offset=2").await, all[2..]);
    assert!(numbers("?offset=3").await.is_empty());
    assert_eq!(numbers("?kind=request").await, all);
    assert!(numbers("?kind=incident").await.is_empty());
    for query in ["?limit=0", "?limit=201"] {
        assert_eq!(w.get(&asker, &format!("/api/cases{query}")).await.0, 422);
    }
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn paging_counts_only_visible_rows_and_has_stable_ties() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("admin", "acme", &["access=admin", "dept=hr"]);
    for name in ["B", "A", "C"] {
        w.ok(
            &admin,
            "/api/requests",
            json!({"catalogue_key":"new-starter","form":{"name":name}}),
        )
        .await;
        w.ok(
            &admin,
            "/api/assets",
            json!({"tag":name,"name":name,"kind":"laptop"}),
        )
        .await;
        w.ok(
            &admin,
            "/api/knowledge",
            json!({"title":"Shared title","body":name,"department":"hr"}),
        )
        .await;
    }
    for (path, max) in [("tasks", 200), ("knowledge", 500), ("assets", 500)] {
        let list = async |query: &str| w.get(&admin, &format!("/api/{path}{query}")).await;
        let (_, rows) = list("").await;
        let all = rows.as_array().unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(list("?limit=2").await.1, json!(all[..2]));
        assert_eq!(list("?limit=2&offset=2").await.1, json!(all[2..]));
        assert_eq!(list("?offset=3").await.1, json!([]));
        assert_eq!(list("?limit=0").await.0, 422);
        assert_eq!(list(&format!("?limit={}", max + 1)).await.0, 422);
    }
    let it = w.who("tech", "acme", &["dept=it"]);
    assert_eq!(w.get(&it, "/api/tasks?limit=1").await.1, json!([]));
    assert_eq!(
        w.get(&admin, "/api/assets?offset=1&limit=1").await.1[0]["tag"],
        "B"
    );
    let log = w.get(&admin, "/api/audit").await.1;
    let after = log[1]["seq"].as_i64().unwrap();
    assert_eq!(
        w.get(&admin, &format!("/api/audit?after={after}")).await.1,
        json!(log.as_array().unwrap()[2..])
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_waiting_case_stops_its_clock() {
    let w = world().await;
    w.set_up("acme").await;
    let asker = w.who("bo", "acme", &[]);
    let agent = w.who("hana", "acme", &["dept=hr"]);
    let made = w
        .ok(
            &asker,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "form": {"name": "Al"}}),
        )
        .await;
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    let change = async |body: Value| {
        let response = w
            .server
            .patch(&case)
            .add_header("authorization", agent.clone())
            .json(&body)
            .await;
        assert_eq!(response.status_code().as_u16(), 200, "{body}");
        w.get(&agent, &case).await.1
    };
    let resolve_due = |seen: &Value| {
        seen["resolve_due"]
            .as_str()
            .unwrap()
            .parse::<jiff::Timestamp>()
            .unwrap()
    };
    for body in [
        json!({"status":"new"}),
        json!({"priority":"normal","assignee":" "}),
    ] {
        let response = w
            .server
            .patch(&case)
            .add_header("authorization", agent.clone())
            .json(&body)
            .await;
        assert_eq!(response.status_code().as_u16(), 422, "{body}");
    }
    assert!(w.get(&asker, &case).await.1["first_response_at"].is_null());
    let before = resolve_due(&change(json!({"status": "waiting"})).await);

    // Nothing runs out while it waits, however long.
    let later = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * 30);
    assert_eq!(
        jobs::escalate(&w.database.pool, "acme", later)
            .await
            .unwrap(),
        0
    );

    // Simulate a wait with a partial minute.
    sqlx::query("UPDATE cases SET waiting_since = now() - interval '3 hours 27 seconds'")
        .execute(&w.database.pool)
        .await
        .unwrap();
    let resumed = change(json!({"status": "in_progress"})).await;
    let moved = resolve_due(&resumed).duration_since(before).as_secs();
    assert!(moved >= 10_827);
    assert!((moved - resumed["paused_seconds"].as_i64().unwrap()).abs() <= 1);
    assert_eq!(resumed["waiting_since"], Value::Null);

    // New targets keep the time already allowed for.
    assert!(change(json!({"priority": "urgent"})).await["resolve_due"].is_null());
    let again = change(json!({"priority": "normal"})).await;
    assert_eq!(resolve_due(&again), resolve_due(&resumed));

    // One change cannot finish a case and re-target it.
    let response = w
        .server
        .patch(&case)
        .add_header("authorization", agent.clone())
        .json(&json!({"status": "cancelled", "priority": "high"}))
        .await;
    assert_eq!(response.status_code().as_u16(), 422);

    // A wait is not time gone: two hours in hand is not yet a warning.
    assert_eq!(
        jobs::escalate(&w.database.pool, "acme", jiff::Timestamp::now())
            .await
            .unwrap(),
        0
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn ready_tasks_pause_only_while_both_ready_and_waiting() {
    let w = world().await;
    w.set_up("acme").await;
    let agent = w.who("agent", "acme", &["dept=it", "dept=hr"]);
    let made = w
        .ok(
            &w.who("asker", "acme", &[]),
            "/api/requests",
            json!({"catalogue_key":"new-starter","form":{"name":"A"}}),
        )
        .await;
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    let status = async |next: &str| {
        let r = w
            .server
            .patch(&case)
            .add_header("authorization", agent.clone())
            .json(&json!({"status":next}))
            .await;
        assert_eq!(r.status_code(), 200);
    };
    let wait = async || {
        status("waiting").await;
        let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
        sqlx::query("UPDATE cases SET waiting_since = now() - interval '1 hour'")
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    let task = async || w.get(&agent, "/api/tasks").await.1[0].clone();
    let due = |row: &Value| {
        row["due_at"]
            .as_str()
            .unwrap()
            .parse::<jiff::Timestamp>()
            .unwrap()
    };
    wait().await;
    w.ok(
        &agent,
        &format!("{case}/tasks/approve"),
        json!({"decision":"approve"}),
    )
    .await;
    let released = task().await;
    assert_eq!(released["paused"], true);
    status("in_progress").await;
    let running = task().await;
    assert_eq!(running["paused"], false);
    assert!(due(&running).duration_since(due(&released)).as_secs() < 60);
    // Simulate two hours of work before the second wait.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query("UPDATE tasks SET due_at = due_at - interval '2 hours' WHERE state = 'ready'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    wait().await;
    let before = task().await;
    assert_eq!(before["paused"], true);
    status("in_progress").await;
    assert!(due(&task().await).duration_since(due(&before)).as_secs() >= 3600);
    // An already late task stays late, even if it is completed during a wait.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query("UPDATE tasks SET due_at = now() - interval '2 hours' WHERE state = 'ready'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    wait().await;
    let late = task().await;
    assert_eq!(late["paused"], false);
    w.ok(
        &agent,
        &format!("{case}/tasks/laptop"),
        json!({"decision":"done"}),
    )
    .await;
    assert_eq!(
        w.get(&agent, &case).await.1["tasks"][1]["due_at"],
        late["due_at"]
    );
    assert_eq!(task().await["paused"], false);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn an_approval_can_be_refused_but_never_by_the_requester() {
    let w = world().await;
    w.set_up("acme").await;
    let boss = w.who("bo", "acme", &["dept=hr"]);
    let other = w.who("hana", "acme", &["dept=hr"]);
    let made = w
        .ok(
            &boss,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "form": {"name": "Al"}}),
        )
        .await;
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    assert_eq!(
        w.post(
            &boss,
            &format!("{case}/tasks/approve"),
            json!({"decision": "approve"})
        )
        .await
        .0,
        403
    );
    w.ok(
        &other,
        &format!("{case}/tasks/approve"),
        json!({"decision": "reject", "note": "no budget"}),
    )
    .await;
    let (_, seen) = w.get(&other, &case).await;
    assert_eq!(seen["status"], "rejected");
    assert_eq!(seen["tasks"][1]["state"], "skipped");

    // Nothing asked is refused; a finished case keeps its priority but may change hands.
    for (change, expected) in [
        (json!({}), 422),
        (json!({"priority": "urgent"}), 422),
        (json!({"assignee": "x".repeat(201)}), 422),
        (json!({"assignee": "hana"}), 200),
    ] {
        let response = w
            .server
            .patch(&case)
            .add_header("authorization", other.clone())
            .json(&change)
            .await;
        assert_eq!(response.status_code().as_u16(), expected, "{change}");
    }
    assert_eq!(w.get(&other, &case).await.1["assignee"], "hana");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn tenants_cannot_see_each_other_and_deactivated_users_are_refused() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let a = w.who("ann", "acme", &["dept=hr"]);
    let b = w.who("bob", "globex", &["dept=hr"]);
    let made = w
        .ok(
            &a,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "form": {"name": "Al"}}),
        )
        .await;
    assert_eq!(made["number"], 1);
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    assert_eq!(w.get(&b, &case).await.0, 404);
    assert_eq!(w.get(&b, "/api/cases").await.1, json!([]));
    // A token with no tenant is refused, and so is one with no token at all.
    assert_eq!(w.server.get("/api/cases").await.status_code(), 401);

    let admin = w.who("admin", "acme", &["access=admin"]);
    let user = w
        .ok(
            &admin,
            "/scim/v2/Users",
            json!({"userName": "ann", "emails": [{"value": "ann@acme.example"}]}),
        )
        .await;
    let gone = w
        .server
        .delete(&format!("/scim/v2/Users/{}", user["id"].as_str().unwrap()))
        .add_header("authorization", admin.clone())
        .await;
    assert_eq!(gone.status_code(), 204);
    assert_eq!(w.get(&a, "/api/cases").await.0, 403);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn breaches_escalate_once_and_analytics_and_assistant_answer() {
    let w = world().await;
    w.set_up("acme").await;
    let hr = w.who("hana", "acme", &["dept=hr"]);
    w.ok(
        &hr,
        "/api/requests",
        json!({"catalogue_key": "new-starter", "form": {"name": "Al"}}),
    )
    .await;
    let later = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(3);
    assert_eq!(
        jobs::escalate(&w.database.pool, "acme", later)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        jobs::escalate(&w.database.pool, "acme", later)
            .await
            .unwrap(),
        0
    );

    let notices = w.get(&hr, "/api/notifications").await.1;
    assert_eq!(
        notices
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["kind"] == "sla.breach")
            .count(),
        2
    );
    let owner_only = w.who("hana", "acme", &[]);
    assert_eq!(
        w.get(&owner_only, "/api/notifications")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let (_, summary) = w.get(&hr, "/api/analytics/summary").await;
    assert_eq!(summary["departments"][0]["breached"], 1);
    assert_eq!(w.get(&hr, "/api/analytics/process").await.0, 200);

    w.ok(
        &hr,
        "/api/knowledge",
        json!({"department": "hr", "title": "Booking annual leave", "body": "Use the HR form."}),
    )
    .await;
    let anyone = w.who("sam", "acme", &[]);
    let got = w
        .ok(
            &anyone,
            "/api/assist",
            json!({"message": "how do I book leave?"}),
        )
        .await;
    assert_eq!(got["articles"][0]["title"], "Booking annual leave");
    w.ok(
        &anyone,
        &format!("/api/assist/{}/feedback", got["id"].as_str().unwrap()),
        json!({"helped": true}),
    )
    .await;

    let found = w
        .ok(
            &hr,
            "/api/documents/extract",
            json!({"text": "Start date: 2027-02-01"}),
        )
        .await;
    assert_eq!(found["fields"][0]["value"], "2027-02-01");
    w.database.close().await;
}

/// A token the test provider signs.
fn provider_token(issuer: &str, claims: &Value) -> String {
    // A throwaway key, published in this file.
    const KEY: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgm6upgKprEdospMx5
FUMtF2vxdlsV3cFGfnn+fNvCoP2hRANCAARifB4LKgA87OiIXxmUbZhJz7YuCcCm
Gc/gtIhTyl+CZJRNvIA6LLb3PfKHFbXDtr3foVOqWsbuncgcMXm+/vd7
-----END PRIVATE KEY-----
";
    let mut header = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::ES256);
    header.kid = Some("k1".into());
    let now = jiff::Timestamp::now().as_second();
    let mut all = json!({"iss": issuer, "aud": "esm", "exp": now + 300, "iat": now});
    all.as_object_mut()
        .unwrap()
        .extend(claims.as_object().unwrap().clone());
    let key = jsonwebtoken::EncodingKey::from_ec_pem(KEY.as_bytes()).unwrap();
    format!(
        "Bearer {}",
        jsonwebtoken::encode(&header, &all, &key).unwrap()
    )
}

#[tokio::test]
#[ignore = "needs PostgreSQL"]
async fn an_openid_provider_signs_people_in_and_only_its_role_map_grants_anything() {
    const ISSUER: &str = "https://id.example.org/realm";
    let w = world().await;
    let settings = oidc::OidcSettings::from_lookup("ESM", |name| match name {
        "ESM_OIDC_ISSUER" => Some(ISSUER.into()),
        "ESM_OIDC_AUDIENCES" => Some("esm".into()),
        "ESM_OIDC_ROLE_MAP" => {
            Some(r#"{"acme-it": {"tenant": ["acme"], "access": ["write"], "dept": ["it"]}}"#.into())
        }
        _ => None,
    })
    .unwrap()
    .unwrap();
    let keys = serde_json::from_value(json!({ "keys": [{
        "kty": "EC", "crv": "P-256", "kid": "k1", "use": "sig", "alg": "ES256",
        "x": "YnweCyoAPOzoiF8ZlG2YSc-2LgnAphnP4LSIU8pfgmQ",
        "y": "lE28gDostvc98ocVtcO2vd-hU6paxu6dyBwxeb7-93s",
    }]}))
    .unwrap();
    let auth = Auth::from(w.keys.verifier("authentication-service", "main-x-service"))
        .with_oidc(oidc::OidcVerifier::with_keys(settings, keys).unwrap());
    w.set_up("acme").await;
    let server = TestServer::new(app::router(&w.context(), auth).unwrap());
    let me = async |token: &str| {
        answer(
            &server
                .get("/api/me")
                .add_header("authorization", token)
                .await,
        )
    };
    let person = json!({"sub": "a1b2", "email": "Sam@example.org", "email_verified": true,
        "roles": ["acme-it"]});

    let (status, value) = me(&provider_token(ISSUER, &person)).await;
    assert_eq!(status, 200, "{value}");
    assert_eq!(value["tenant"], "acme");
    assert_eq!(value["departments"], json!(["it"]));

    // A tenant claimed by the token itself counts for nothing (role_map only).
    let claiming = json!({"sub": "x", "email_verified": true, "tenant": "acme", "attrs": {"tenant": ["acme"]}});
    assert_eq!(me(&provider_token(ISSUER, &claiming)).await.0, 403);
    // Missing email_verified is refused fail-closed with 401 when require_verified_email is true.
    let unverified = json!({"sub": "x", "roles": ["acme-it"]});
    assert_eq!(me(&provider_token(ISSUER, &unverified)).await.0, 401);
    // Another issuer is left to the PASETO verifier, which refuses it.
    assert_eq!(
        me(&provider_token("https://elsewhere.example", &person))
            .await
            .0,
        401
    );
    // The authentication service's tokens still work alongside.
    assert_eq!(me(&w.who("ada", "acme", &[])).await.0, 200);

    // Deprovisioned by the email SCIM knows.
    let admin = w.who("admin", "acme", &["access=admin"]);
    let (status, user) = answer(
        &server
            .post("/scim/v2/Users")
            .add_header("authorization", admin)
            .json(&json!({"userName": "sam@example.org", "active": false}))
            .await,
    );
    assert!(status < 300, "{user}");
    assert_eq!(me(&provider_token(ISSUER, &person)).await.0, 403);
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn email_round_trip_is_private_threaded_and_retryable() {
    let w = world().await;
    let gateway = w.who("mail", "acme", &["svc=true"]);
    let other = w.who("another", "acme", &["svc=true"]);
    let agent = w.who("hr", "acme", &["dept=hr"]);
    let requester = w.who("asker", "acme", &[]);
    let admin = w.who("admin", "acme", &["access=admin"]);
    let second = w.who("mail", "second", &["svc=true"]);
    for tenant in ["acme", "second"] {
        w.set_up(tenant).await;
        for name in ["asker", "another"] {
            w.ok(
                &w.who("admin", tenant, &["access=admin"]),
                "/scim/v2/Users",
                json!({"userName":name,"emails":[{"value":format!("{name}@example.org")}]}),
            )
            .await;
        }
    }
    let send = async |who: &str, sender: &str, id: &str, extra: &str| {
        let raw = format!(
            "Message-ID: <{id}@example.org>\r\nFrom: {sender}@example.org\r\nReply-To: wrong@example.org\r\nSubject: Help\r\n{extra}\r\nMessage {id}"
        );
        answer(
            &w.server
                .post("/api/channels/email/raw?catalogue_key=new-starter")
                .add_header("authorization", who)
                .add_header("x-esm-sender", format!("{sender}@example.org"))
                .bytes(raw.into())
                .content_type("message/rfc822")
                .await,
        )
    };
    assert_eq!(send(&agent, "asker", "one", "").await.0, 403);
    assert_eq!(send(&gateway, "unknown", "one", "").await.0, 403);
    assert_eq!(
        send(
            &gateway,
            "asker",
            "away",
            "Auto-Submitted: auto-replied\r\n"
        )
        .await
        .0,
        204
    );
    let (first, retry) = tokio::join!(
        send(&gateway, "asker", "one", ""),
        send(&gateway, "asker", "one", "")
    );
    assert_eq!(first, retry);
    let (status, made) = first;
    assert_eq!(status, 200, "{made}");
    assert_eq!(made["number"], 1);
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    let path = format!("{case}/comments");
    let thread = "In-Reply-To: <one@example.org>\r\n";
    assert_eq!(send(&second, "asker", "two", thread).await.0, 404);
    let (status, separate) = send(&second, "asker", "one", "").await;
    assert_eq!(status, 200);
    assert_ne!(separate["id"], made["id"]);
    // A matching subject is not a thread. References spanning cases are ambiguous.
    let (status, unrelated) = send(&gateway, "asker", "other", "").await;
    assert_eq!(status, 200);
    assert_ne!(unrelated["id"], made["id"]);
    let mixed = "References: <one@example.org> <other@example.org>\r\n";
    assert_eq!(send(&gateway, "asker", "two", mixed).await.0, 404);
    assert_eq!(send(&other, "asker", "two", thread).await.0, 404);
    assert_eq!(send(&gateway, "another", "two", thread).await.0, 404);
    assert_eq!(send(&gateway, "another", "one", "").await.0, 404);
    for _ in 0..2 {
        assert_eq!(send(&gateway, "asker", "two", thread).await.1, made);
    }
    let seen = w.get(&agent, &case).await.1;
    assert_eq!(seen["can_email"], true);
    assert_eq!(seen["description"], "Message one");
    assert_eq!(seen["comments"].as_array().unwrap().len(), 1);
    assert_eq!(seen["comments"][0]["author"], "asker");
    assert!(seen["first_response_at"].is_null());
    assert_eq!(w.get(&gateway, &case).await.0, 404);
    let claim = "/api/channels/email/replies/claim";
    let reply = json!({"body":"Our reply","email_reply":true});
    // The legacy intake remains independent. A refused send rolls back its comment too.
    let legacy = w.ok(&gateway,"/api/channels/email",json!({
        "from":"asker@example.org","catalogue_key":"new-starter","subject":"Help","body":"Parsed"
    })).await;
    let old = format!("/api/cases/{}", legacy["id"].as_str().unwrap());
    assert_eq!(
        w.post(&agent, &format!("{old}/comments"), reply.clone())
            .await
            .0,
        422
    );
    let untouched = w.get(&agent, &old).await.1;
    assert_eq!(untouched["comments"], json!([]));
    assert!(untouched["first_response_at"].is_null());
    assert_eq!(w.post(&requester, &path, reply.clone()).await.0, 403);
    assert_eq!(
        w.post(
            &agent,
            &path,
            json!({"body":"private","internal":true,"email_reply":true})
        )
        .await
        .0,
        403
    );
    w.ok(&agent, &path, json!({"body":"private","internal":true}))
        .await;
    w.ok(&agent, &path, json!({"body":"Portal only"})).await;
    assert_eq!(w.post(&gateway, claim, json!({})).await.0, 204);
    w.ok(&agent, &path, reply.clone()).await;
    assert_eq!(w.post(&agent, claim, json!({})).await.0, 403);
    for who in [&other, &second] {
        assert_eq!(w.post(who, claim, json!({})).await.0, 204);
    }
    let outbound = w.ok(&gateway, claim, json!({})).await;
    assert_eq!(outbound["to"], "asker@example.org");
    assert_eq!(outbound["in_reply_to"], "two@example.org");
    assert_eq!(outbound["body"], "Our reply");
    assert!(!outbound.to_string().contains("private"));
    assert_eq!(w.post(&gateway, claim, json!({})).await.0, 204);
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query("UPDATE case_mail SET claimed_until = now() WHERE claimed_until IS NOT NULL")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(w.ok(&gateway, claim, json!({})).await, outbound);
    let ack = format!(
        "/api/channels/email/replies/{}/delivered",
        outbound["id"].as_str().unwrap()
    );
    assert_eq!(w.post(&other, &ack, json!({})).await.0, 404);
    w.ok(&gateway, &ack, json!({})).await;
    assert_eq!(w.post(&gateway, claim, json!({})).await.0, 204);
    let reference = format!(
        "References: <{}>\r\n",
        outbound["message_id"].as_str().unwrap()
    );
    assert_eq!(send(&gateway, "asker", "three", &reference).await.1, made);
    let comments = w.get(&requester, &case).await.1["comments"].clone();
    assert_eq!(comments.as_array().unwrap().len(), 4);
    assert_eq!(comments[3]["body"], "Message three");
    // Pending mail prevents erasure. Once delivered, retries and mixed references
    // cannot recreate deleted content or append it to an unrelated live thread.
    let archived = format!("/api/cases/{}", unrelated["id"].as_str().unwrap());
    let owner = w.who("owner", "acme", &["access=admin", "dept=hr"]);
    w.ok(&agent, &format!("{archived}/comments"), reply.clone())
        .await;
    assert_eq!(
        w.server
            .patch(&archived)
            .add_header("authorization", owner.clone())
            .json(&json!({"status":"cancelled"}))
            .await
            .status_code(),
        200
    );
    let erase = format!("{archived}/erase");
    let confirm = json!({"number":unrelated["number"]});
    assert_eq!(w.post(&owner, &erase, confirm.clone()).await.0, 422);
    let pending = w.ok(&gateway, claim, json!({})).await;
    w.ok(
        &gateway,
        &format!(
            "/api/channels/email/replies/{}/delivered",
            pending["id"].as_str().unwrap()
        ),
        json!({}),
    )
    .await;
    w.ok(&owner, &erase, confirm).await;
    assert_eq!(send(&gateway, "asker", "other", "").await.0, 404);
    assert_eq!(send(&gateway, "asker", "mixed", mixed).await.0, 404);
    assert_eq!(send(&second, "asker", "other", "").await.0, 200);
    w.ok(&agent, &path, reply).await;
    w.ok(
        &admin,
        "/scim/v2/Users",
        json!({"userName":"ambiguous","emails":[{"value":"asker@example.org"}]}),
    )
    .await;
    assert_eq!(w.post(&gateway, claim, json!({})).await.0, 204);
    assert_eq!(send(&gateway, "asker", "four", thread).await.0, 403);
    let log = w.get(&admin, "/api/audit").await.1.to_string();
    assert!(log.contains("email.delivered"));
    for hidden in ["Our reply", "Message one", "asker@example.org", "private"] {
        assert!(!log.contains(hidden));
    }
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn inbox_follows_current_roles_and_keeps_personal_receipts() {
    let w = world().await;
    w.set_up("acme").await;
    let hr = w.who("agent", "acme", &["dept=hr"]);
    let second = w.who("colleague", "acme", &["dept=hr"]);
    let it = w.who("tech", "acme", &["dept=it"]);
    let admin = w.who("admin", "acme", &["access=admin"]);
    let requester = w.who("asker", "acme", &[]);
    let former = w.who("agent", "acme", &[]);
    let elsewhere = w.who("agent", "elsewhere", &["dept=hr"]);
    let made = w.ok(&requester,"/api/requests",
        json!({"catalogue_key":"new-starter","subject":"Confidential subject","form":{"name":"Secret"}})).await;
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    let inbox = async |who: &str| {
        let (status, rows) = w.get(who, "/api/notifications").await;
        assert_eq!(status, 200, "{rows}");
        rows
    };
    let unread = async |who: &str| {
        w.get(who, "/api/me").await.1["unread_notifications"]
            .as_i64()
            .unwrap()
    };
    let initial = inbox(&hr).await;
    assert_eq!(initial[0]["kind"], "approval.ready");
    assert_eq!(initial[1]["kind"], "case.created");
    assert_eq!(initial[1]["case_number"], made["number"]);
    assert_eq!(unread(&hr).await, 2);
    assert_eq!(unread(&requester).await, 1);
    let also_hr = w.who("asker", "acme", &["dept=hr"]);
    assert_eq!(unread(&also_hr).await, 1);
    assert_eq!(
        w.get(&hr, "/api/notifications?limit=1&offset=1").await.1,
        json!([initial[1]])
    );
    assert_eq!(w.get(&hr, "/api/notifications?limit=201").await.0, 422);
    let mark = format!(
        "/api/notifications/{}/read",
        initial[0]["id"].as_str().unwrap()
    );
    for who in [&it, &admin, &elsewhere, &former] {
        assert_eq!(inbox(who).await, json!([]));
        assert_eq!(unread(who).await, 0);
        assert_eq!(w.post(who, &mark, json!({})).await.0, 404);
    }
    assert_eq!(w.post(&requester, &mark, json!({})).await.0, 404);
    for _ in 0..2 {
        w.ok(&hr, &mark, json!({})).await;
    }
    assert_eq!(inbox(&hr).await[0]["read"], true);
    assert_eq!(unread(&hr).await, 1);
    assert_eq!(inbox(&second).await[0]["read"], false);
    assert_eq!(unread(&second).await, 2);
    let comments = format!("{case}/comments");
    w.ok(
        &hr,
        &comments,
        json!({"body":"Private note","internal":true}),
    )
    .await;
    assert_eq!(unread(&requester).await, 1);
    assert_eq!(unread(&second).await, 2);
    w.ok(&hr, &comments, json!({"body":"Public reply"})).await;
    assert_eq!(unread(&hr).await, 1);
    assert_eq!(inbox(&requester).await[0]["kind"], "case.commented");
    w.ok(&requester, &comments, json!({"body":"Thank you"}))
        .await;
    assert_eq!(unread(&requester).await, 2);
    assert_eq!(unread(&hr).await, 2);
    let patch = w
        .server
        .patch(&case)
        .add_header("authorization", hr.clone())
        .json(&json!({"assignee":"agent","priority":"high"}))
        .await;
    assert_eq!(patch.status_code(), 200);
    assert_eq!(unread(&hr).await, 4);
    assert_eq!(unread(&second).await, 5);
    assert_eq!(inbox(&hr).await[1]["kind"], "case.assigned");
    assert_eq!(inbox(&requester).await[0]["state"], "high");
    assert_eq!(inbox(&former).await, json!([]));
    w.ok(
        &hr,
        &format!("{case}/tasks/approve"),
        json!({"decision":"approve"}),
    )
    .await;
    let tasks = inbox(&it).await;
    assert_eq!(tasks.as_array().unwrap().len(), 1);
    assert_eq!(tasks[0]["kind"], "task.ready");
    assert_eq!(tasks[0]["case_id"], made["id"]);
    assert_eq!(inbox(&requester).await[0]["state"], "in_progress");
    let rows = inbox(&hr).await.to_string();
    for content in [
        "Confidential",
        "Secret",
        "Private note",
        "Public reply",
        "Thank you",
        "asker",
    ] {
        assert!(!rows.contains(content));
    }
    let log = w.get(&hr_member(&w), "/api/audit").await.1;
    let log = log.as_array().unwrap();
    assert_eq!(
        log.iter()
            .filter(|r| r["action"] == "notification.read")
            .count(),
        1
    );
    assert!(log.iter().any(|r| r["action"] == "case.read"
        && r["actor"] == "tech"
        && r["detail"]["via"] == "notification"));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn named_approval_uses_current_direct_cover_only() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("admin", "acme", &["access=admin"]);
    let agent = |name| w.who(name, "acme", &["dept=hr"]);
    let lead = agent("lead");
    let deputy = agent("deputy");
    let requester = agent("requester");
    let other = agent("other");
    let outside = w.who("deputy", "acme", &["dept=it"]);
    let separate = w.who("lead", "another", &["dept=hr"]);
    w.ok(&admin, "/api/workflows", json!({"key":"onboard","name":"Named approval","steps":[
        {"key":"approve","title":"Approve","department":"hr","kind":"approval","approver":"lead"}
    ]})).await;
    let request = json!({"catalogue_key":"new-starter","form":{"name":"Starter"}});
    let made = w.ok(&requester, "/api/requests", request.clone()).await;
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    let task = format!("{case}/tasks/approve");
    let decision = json!({"decision":"approve","note":"private decision"});
    let covers = "/api/approval-cover";
    let active =
        |name: &str| json!({"department":"hr","deputy":name,"ends_at":"2099-02-01T00:00:00Z"});
    let save = async |who: &str, body: Value| {
        answer(
            &w.server
                .put(covers)
                .add_header("authorization", who)
                .json(&body)
                .await,
        )
    };
    let revoke = async |who: &str, saved: &Value| {
        let path = format!("{covers}/{}/revoke", saved["id"].as_str().unwrap());
        w.server
            .post(&path)
            .add_header("authorization", who)
            .await
            .status_code()
            .as_u16()
    };
    let sees_notice = async |who: &str| {
        w.get(who, "/api/notifications")
            .await
            .1
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "approval.ready")
    };
    assert_eq!(w.get(&lead, &case).await.1["tasks"][0]["can_decide"], true);
    assert_eq!(
        w.get(&deputy, &case).await.1["tasks"][0]["can_decide"],
        false
    );
    assert_eq!(w.get(&deputy, "/api/tasks").await.1, json!([]));
    assert!(sees_notice(&lead).await);
    assert!(!sees_notice(&deputy).await);
    assert_eq!(save(&outside, active("other")).await.0, 403);
    for invalid in [
        active("lead"),
        active(" "),
        json!({"department":"hr","deputy":"deputy","ends_at":"2000-01-01T00:00:00Z"}),
        json!({"department":"hr","deputy":"deputy","starts_at":"2099-03-01T00:00:00Z","ends_at":"2099-02-01T00:00:00Z"}),
    ] {
        assert_eq!(save(&lead, invalid).await.0, 422);
    }
    let mut future = active("deputy");
    future["starts_at"] = json!("2099-01-01T00:00:00+02:00");
    let (status, first) = save(&lead, future).await;
    assert_eq!(status, 200, "{first}");
    assert_eq!(w.get(&lead, covers).await.1[0]["id"], first["id"]);
    assert_eq!(w.post(&deputy, &task, decision.clone()).await.0, 403);
    let (_, current) = save(&lead, active("deputy")).await;
    assert_eq!(revoke(&lead, &first).await, 404);
    for who in [&deputy, &separate] {
        assert_eq!(w.get(who, covers).await.1, json!([]));
        assert_eq!(revoke(who, &current).await, 404);
    }
    assert_eq!(w.get(&outside, &case).await.0, 404);
    assert_eq!(w.post(&outside, &task, decision.clone()).await.0, 404);
    assert_eq!(w.get(&deputy, "/api/tasks").await.1[0]["approver"], "lead");
    assert!(sees_notice(&deputy).await);
    assert_eq!(
        w.get(&deputy, &case).await.1["tasks"][0]["can_decide"],
        true
    );
    assert_eq!(revoke(&lead, &current).await, 200);
    assert!(!sees_notice(&deputy).await);
    assert_eq!(w.post(&deputy, &task, decision.clone()).await.0, 403);

    assert_eq!(save(&lead, active("requester")).await.0, 200);
    assert!(!sees_notice(&requester).await);
    assert_eq!(w.post(&requester, &task, decision.clone()).await.0, 403);
    assert_eq!(save(&lead, active("deputy")).await.0, 200);
    // Move the period into the past without sleeping.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query("UPDATE approval_cover SET starts_at = now() - interval '2 hours', ends_at = now() - interval '1 hour'")
        .execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(w.get(&lead, covers).await.1, json!([]));
    assert_eq!(w.post(&deputy, &task, decision.clone()).await.0, 403);

    assert_eq!(save(&lead, active("deputy")).await.0, 200);
    assert_eq!(save(&deputy, active("other")).await.0, 200);
    assert_eq!(w.post(&other, &task, decision.clone()).await.0, 403);
    w.ok(&deputy, &task, decision).await;
    let detail = w.get(&lead, &case).await.1;
    assert_eq!(detail["status"], "resolved");
    assert_eq!(detail["tasks"][0]["completed_by"], "deputy");
    let log = w.get(&hr_member(&w), "/api/audit").await.1;
    assert!(
        log.as_array()
            .unwrap()
            .iter()
            .any(|r| r["action"] == "approval.decided"
                && r["actor"] == "deputy"
                && r["detail"]["on_behalf_of"] == "lead")
    );
    assert!(!log.to_string().contains("private decision"));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    let second = w.ok(&requester, "/api/requests", request).await;
    w.ok(
        &lead,
        &format!(
            "/api/cases/{}/tasks/approve",
            second["id"].as_str().unwrap()
        ),
        json!({"decision":"reject"}),
    )
    .await;
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn holds_protect_cases_and_links_and_erasure_keeps_the_audit_chain() {
    let w = world().await;
    w.set_up("acme").await;
    let root = w.who("owner", "acme", &["access=admin", "dept=hr"]);
    let admin = w.who("outside", "acme", &["access=admin"]);
    let hr = w.who("agent", "acme", &["dept=hr"]);
    let requester = w.who("asker", "acme", &[]);
    let other = w.who("owner", "second", &["access=admin", "dept=hr"]);
    let request = json!({"catalogue_key":"new-starter","form":{"name":"Sensitive answer"}});
    let made = w.ok(&requester, "/api/requests", request.clone()).await;
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    let erase = format!("{case}/erase");
    let confirm = json!({"number":made["number"]});
    let hold = async |who: &str, path: &str, on: bool| {
        w.server
            .put(&format!("{path}/legal-hold"))
            .add_header("authorization", who)
            .json(&json!({"legal_hold":on}))
            .await
            .status_code()
            .as_u16()
    };
    assert_eq!(w.post(&root, &erase, confirm.clone()).await.0, 422);
    for (who, status) in [(&admin, 404), (&other, 404), (&hr, 403), (&requester, 403)] {
        assert_eq!(hold(who, &case, true).await, status);
        assert_eq!(w.post(who, &erase, confirm.clone()).await.0, status);
    }
    assert_eq!(hold(&root, &case, true).await, 200);
    assert_eq!(w.get(&root, &case).await.1["legal_hold"], true);
    assert!(w.get(&hr, &case).await.1.get("legal_hold").is_none());
    assert!(w.get(&requester, &case).await.1.get("legal_hold").is_none());
    let notification = w.get(&requester, "/api/notifications").await.1[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    w.ok(
        &requester,
        &format!("/api/notifications/{notification}/read"),
        json!({}),
    )
    .await;
    w.ok(
        &root,
        "/api/assets",
        json!({"tag":"A","name":"Desk","kind":"desk"}),
    )
    .await;
    w.ok(&hr, &format!("{case}/assets"), json!({"tag":"A"}))
        .await;
    w.ok(
        &hr,
        &format!("{case}/comments"),
        json!({"body":"Sensitive comment","internal":true}),
    )
    .await;
    w.ok(
        &hr,
        &format!("{case}/tasks/approve"),
        json!({"decision":"reject","note":"Sensitive note"}),
    )
    .await;
    assert_eq!(w.post(&root, &erase, confirm.clone()).await.0, 422);
    // A direct database deletion under the application role also respects a hold.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    assert_eq!(
        sqlx::query("DELETE FROM cases WHERE legal_hold")
            .execute(&mut *tx)
            .await
            .unwrap()
            .rows_affected(),
        0
    );
    tx.rollback().await.unwrap();
    let linked = w.ok(&requester, "/api/requests", request).await;
    let second = format!("/api/cases/{}", linked["id"].as_str().unwrap());
    w.ok(
        &hr,
        &format!("{second}/links"),
        json!({"to":made["id"],"relation":"relates_to"}),
    )
    .await;
    assert_eq!(hold(&root, &second, true).await, 200);
    assert_eq!(hold(&root, &case, false).await, 200);
    assert_eq!(w.post(&root, &erase, confirm.clone()).await.0, 422);
    assert_eq!(hold(&root, &second, false).await, 200);
    assert_eq!(w.post(&root, &erase, json!({"number":999})).await.0, 422);
    let before = w.get(&root, "/api/audit").await.1;
    w.ok(&root, &erase, confirm.clone()).await;
    assert_eq!(w.post(&root, &erase, confirm).await.0, 404);
    assert_eq!(w.get(&requester, &case).await.0, 404);
    assert_eq!(w.get(&hr, &second).await.1["links"], json!([]));
    assert_eq!(w.get(&hr, "/api/assets").await.1[0]["tag"], "A");
    assert_eq!(
        w.post(
            &requester,
            &format!("/api/notifications/{notification}/read"),
            json!({})
        )
        .await
        .0,
        404
    );
    let log = w.get(&root, "/api/audit").await.1;
    assert!(
        log.as_array()
            .unwrap()
            .starts_with(before.as_array().unwrap())
    );
    assert!(
        log.as_array()
            .unwrap()
            .iter()
            .any(|r| r["action"] == "case.erased"
                && r["actor"] == "owner"
                && r["subject"] == made["id"])
    );
    assert!(!log.to_string().contains("Sensitive"));
    assert_eq!(w.get(&root, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn retention_is_opt_in_and_waits_for_final_status_and_recent_comments() {
    let w = world().await;
    let root = w.who("manager", "acme", &["access=admin", "dept=hr"]);
    let set = async |who: &str, days: i32| {
        w.server
            .put("/api/retention")
            .add_header("authorization", who)
            .json(&json!({"department":"hr","retention_days":days}))
            .await
            .status_code()
            .as_u16()
    };
    let sweep = async || jobs::expire_cases(&w.database.pool, "acme").await.unwrap();
    for tenant in ["acme", "second"] {
        w.set_up(tenant).await;
        let who = w.who("manager", tenant, &["access=admin", "dept=hr"]);
        w.ok(
            &who,
            "/api/catalogue",
            json!({"key":"plain","name":"Plain","department":"hr"}),
        )
        .await;
        for state in ["cancelled", "closed", "resolved", "cancelled", "cancelled"] {
            let made = w
                .ok(&who, "/api/requests", json!({"catalogue_key":"plain"}))
                .await;
            let path = format!("/api/cases/{}", made["id"].as_str().unwrap());
            let status = async |next: &str| {
                let response = w
                    .server
                    .patch(&path)
                    .add_header("authorization", who.clone())
                    .json(&json!({"status":next}))
                    .await;
                assert_eq!(response.status_code(), 200);
            };
            if state == "closed" {
                status("resolved").await;
            }
            status(state).await;
            if made["number"] == 3 {
                assert_eq!(
                    w.post(&who, &format!("{path}/erase"), json!({"number":3}))
                        .await
                        .0,
                    422
                );
            }
            if made["number"] == 4 {
                w.ok(
                    &who,
                    &format!("{path}/comments"),
                    json!({"body":"Recent update"}),
                )
                .await;
            }
        }
        let mut tx = db::begin(&w.database.pool, tenant).await.unwrap();
        sqlx::query("UPDATE case_events SET at=now()-interval '31 days' WHERE case_id IN (SELECT id FROM cases WHERE number < 5)")
            .execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
    }
    assert_eq!(sweep().await, 0);
    assert_eq!(set(&w.who("agent", "acme", &["dept=hr"]), 30).await, 403);
    assert_eq!(
        set(&w.who("admin", "acme", &["access=admin"]), 30).await,
        403
    );
    for days in [-1, 36501] {
        assert_eq!(set(&root, days).await, 422);
    }
    assert_eq!(set(&root, 30).await, 200);
    assert_eq!(set(&root, 0).await, 200);
    assert_eq!(sweep().await, 0);
    assert_eq!(set(&root, 30).await, 200);
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query("UPDATE cases SET legal_hold=true WHERE number=1")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (first, second) = tokio::join!(sweep(), sweep());
    assert_eq!(first + second, 1);
    let cases = w.get(&root, "/api/cases").await.1;
    assert_eq!(cases.as_array().unwrap().len(), 4);
    let held = cases
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["number"] == 1)
        .unwrap();
    assert_eq!(
        w.server
            .put(&format!(
                "/api/cases/{}/legal-hold",
                held["id"].as_str().unwrap()
            ))
            .add_header("authorization", root.clone())
            .json(&json!({"legal_hold":false}))
            .await
            .status_code(),
        200
    );
    assert_eq!(sweep().await, 1);
    assert_eq!(
        w.get(&root, "/api/cases").await.1.as_array().unwrap().len(),
        3
    );
    let another = w.who("manager", "second", &["access=admin", "dept=hr"]);
    assert_eq!(
        w.get(&another, "/api/cases")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let log = w.get(&root, "/api/audit").await.1;
    assert_eq!(
        log.as_array()
            .unwrap()
            .iter()
            .filter(|e| e["action"] == "case.erased" && e["detail"]["source"] == "retention")
            .count(),
        2
    );
    assert_eq!(w.get(&root, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn openapi_is_guarded_and_its_examples_open_a_case() {
    let w = world().await;
    let path = "/api/openapi.json";
    w.server.get(path).await.assert_status_unauthorized();
    let reader = w.who("reader", "acme", &[]);
    let response = w
        .server
        .get(path)
        .add_header("authorization", reader.clone())
        .await;
    response
        .assert_status_ok()
        .assert_header("content-type", "application/json");
    assert_eq!(response.text(), include_str!("../openapi.json"));
    let doc: Value = response.json();
    let example = |path: &str, method: &str| {
        doc["paths"][path][method]["requestBody"]["content"]["application/json"]["example"].clone()
    };
    let owner = w.who("owner", "acme", &["access=admin", "dept=ops"]);
    for path in ["/api/departments", "/api/workflows", "/api/catalogue"] {
        w.ok(&owner, path, example(path, "post")).await;
    }
    let request = "/api/requests";
    let made = w.ok(&reader, request, example(request, "post")).await;
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    w.ok(
        &reader,
        &format!("{case}/comments"),
        example("/api/cases/{id}/comments", "post"),
    )
    .await;
    w.ok(
        &owner,
        &format!("{case}/tasks/approve"),
        example("/api/cases/{id}/tasks/{key}", "post"),
    )
    .await;
    let (status, detail) = w.get(&reader, &case).await;
    assert_eq!(status, 200);
    assert_eq!(detail["status"], "resolved");
    assert_eq!(detail["comments"].as_array().unwrap().len(), 1);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn read_and_write_windows_are_atomic_and_scoped_to_one_tenant_and_subject() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("second").await;
    let token = w.who("reader", "acme", &[]);
    let replica = TestServer::new(
        app::router(
            &w.context(),
            w.keys.verifier("authentication-service", "main-x-service"),
        )
        .unwrap(),
    );
    // Put this actor one read away from the default limit and at the write limit.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query("INSERT INTO request_windows (subject,bucket,resets_at,hits) VALUES \
        ('reader','read',now()+interval '60 seconds',599), ('reader','write',now()+interval '60 seconds',120)")
        .execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let get = async |server: &TestServer| {
        server
            .get("/api/me")
            .add_header("authorization", token.clone())
            .await
    };
    let (a, b) = tokio::join!(get(&w.server), get(&replica));
    let mut codes = [a.status_code().as_u16(), b.status_code().as_u16()];
    codes.sort_unstable();
    assert_eq!(codes, [200, 429]);
    let blocked = get(&replica).await;
    assert_eq!(blocked.status_code(), 429);
    assert_eq!(blocked.json::<Value>()["code"], "rate_limited");
    let delay = blocked.headers()["retry-after"]
        .to_str()
        .unwrap()
        .parse::<u32>()
        .unwrap();
    assert!((1..=60).contains(&delay));
    let make = json!({"catalogue_key":"new-starter","form":{"name":"Starter"}});
    assert_eq!(w.post(&token, "/api/requests", make.clone()).await.0, 429);
    assert_eq!(w.get(&w.who("other", "acme", &[]), "/api/me").await.0, 200);
    assert_eq!(
        w.get(&w.who("reader", "second", &[]), "/api/me").await.0,
        200
    );
    assert_eq!(w.server.get("/_health/live").await.status_code(), 200);
    let admin = w.who("admin", "acme", &["access=admin"]);
    let records = w.get(&admin, "/api/audit").await.1;
    assert_eq!(
        records
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["action"] == "rate.limited")
            .count(),
        2
    );
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query("UPDATE request_windows SET resets_at=now() WHERE subject='reader'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(get(&replica).await.status_code(), 200);
    jobs::expire_requests(&w.database.pool, "acme")
        .await
        .unwrap();
    assert_eq!(w.ok(&token, "/api/requests", make).await["number"], 1);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn retries_share_one_committed_case_and_recheck_permissions() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("elsewhere").await;
    let ask = w.who("asker", "acme", &[]);
    let agent = w.who("agent", "acme", &["access=admin", "dept=hr"]);
    let post = async |who: &str, path: &str, key: &str, body: &Value| {
        w.server
            .post(path)
            .add_header("authorization", who)
            .add_header("idempotency-key", key)
            .json(body)
            .await
    };
    let replay =
        |response: &axum_test::TestResponse| response.headers().contains_key("idempotent-replayed");
    let submission = json!({"catalogue_key":"new-starter","form":{"name":"Private input"}});
    let path = "/api/requests";
    let key = "unique-attempt";
    for invalid in ["bad key", &"x".repeat(129)] {
        assert_eq!(
            post(&ask, path, invalid, &submission).await.status_code(),
            400
        );
    }
    let duplicate = w
        .server
        .post(path)
        .add_header("authorization", ask.clone())
        .add_header("idempotency-key", "first")
        .add_header("idempotency-key", "second")
        .json(&submission)
        .await;
    assert_eq!(duplicate.status_code(), 400);
    let invalid = json!({"catalogue_key":"new-starter","form":{}});
    assert_eq!(post(&ask, path, key, &invalid).await.status_code(), 422);
    let (a, b) = tokio::join!(
        post(&ask, path, key, &submission),
        post(&ask, path, key, &submission)
    );
    assert_eq!(a.status_code(), 200, "{}", a.text());
    assert_eq!(answer(&a), answer(&b));
    assert_ne!(replay(&a), replay(&b));
    let made = a.json::<Value>();
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    let equivalent =
        json!({"catalogue_key":"new-starter","subject":"","form":{"name":"Private input"}});
    assert!(replay(&post(&ask, path, key, &equivalent).await));
    assert_eq!(post(&ask, path, key, &invalid).await.status_code(), 409);
    let comment = format!("{case}/comments");
    let body = json!({"body":"Private text"});
    assert_eq!(post(&ask, &comment, key, &body).await.status_code(), 409);
    let first = post(&ask, &comment, "note", &body).await;
    assert_eq!(first.status_code(), 200);
    assert!(replay(&post(&ask, &comment, "note", &body).await));
    let seen = w.get(&ask, &case).await.1;
    assert_eq!(seen["comments"].as_array().unwrap().len(), 1);
    let assign = async || {
        w.server
            .patch(&case)
            .add_header("authorization", agent.clone())
            .add_header("idempotency-key", "patch")
            .json(&json!({"assignee":"agent"}))
            .await
    };
    assert_eq!(assign().await.status_code(), 200);
    assert!(replay(&assign().await));
    let approve = format!("{case}/tasks/approve");
    let decision = json!({"decision":"reject"});
    assert_eq!(
        post(&agent, &approve, "decide", &decision)
            .await
            .status_code(),
        200
    );
    assert!(replay(&post(&agent, &approve, "decide", &decision).await));
    let former = w.who("agent", "acme", &["dept=it"]);
    assert_eq!(
        post(&former, &approve, "decide", &decision)
            .await
            .status_code(),
        403
    );
    let log = w.get(&agent, "/api/audit").await.1;
    for action in [
        "case.created",
        "case.commented",
        "case.assigned",
        "approval.decided",
    ] {
        assert_eq!(
            log.as_array()
                .unwrap()
                .iter()
                .filter(|r| r["action"] == action)
                .count(),
            1
        );
    }
    assert!(!log.to_string().contains("Private"));
    assert!(!log.to_string().contains(key));
    for token in [
        w.who("other", "acme", &[]),
        w.who("asker", "elsewhere", &[]),
    ] {
        let another = post(&token, path, key, &submission).await;
        assert_eq!(another.status_code(), 200);
        assert_ne!(another.json::<Value>()["id"], made["id"]);
    }
    w.ok(
        &agent,
        &format!("{case}/erase"),
        json!({"number":made["number"]}),
    )
    .await;
    assert_eq!(post(&ask, path, key, &submission).await.status_code(), 404);
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query("UPDATE request_receipts SET expires_at=now()-interval '1 second'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // The worker and the requester may reach the expired key at the same time.
    let (fresh, cleanup) = tokio::join!(
        post(&ask, path, key, &submission),
        jobs::expire_requests(&w.database.pool, "acme")
    );
    cleanup.unwrap();
    assert_eq!(fresh.status_code(), 200);
    assert!(!replay(&fresh));
    assert!(replay(&post(&ask, path, key, &submission).await));

    let gateway = w.who("mail", "acme", &["svc=true"]);
    let email = json!({"catalogue_key":"new-starter","from":"inbox@example.org","subject":"Help","body":"Question"});
    let origin = "/api/channels/email";
    let first = post(&gateway, origin, key, &email).await;
    assert_eq!(first.status_code(), 200);
    assert_eq!(
        answer(&post(&gateway, origin, key, &email).await),
        answer(&first)
    );
    assert_eq!(w.get(&agent, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL and PostgreSQL 19 clients (make test-recovery)"]
async fn recovery_drill() {
    struct Snapshot {
        requester: String,
        admin: String,
        body: Value,
        made: Value,
        case: String,
        history: Value,
    }
    let mut w = world().await;
    let mut snapshots = Vec::new();
    for tenant in ["north", "south"] {
        w.set_up(tenant).await;
        let requester = w.who("requester", tenant, &[]);
        let admin = w.who("admin", tenant, &["access=admin", "dept=hr"]);
        let body = json!({"catalogue_key":"new-starter","form":{"name":tenant}});
        let made = w
            .server
            .post("/api/requests")
            .add_header("authorization", &requester)
            .add_header("idempotency-key", "drill")
            .json(&body)
            .await;
        assert_eq!(made.status_code(), 200);
        let made = made.json::<Value>();
        let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
        let hold = w
            .server
            .put(&format!("{case}/legal-hold"))
            .add_header("authorization", &admin)
            .json(&json!({"legal_hold":true}))
            .await;
        assert_eq!(hold.status_code(), 200);
        let (status, history) = w.get(&admin, "/api/audit").await;
        assert_eq!(status, 200);
        assert!(!history.as_array().unwrap().is_empty());
        snapshots.push(Snapshot {
            requester,
            admin,
            body,
            made,
            case,
            history,
        });
    }

    // The script requires a fresh target. Only drop our generated database after success.
    let target = format!("esm_drill_{}", uuid::Uuid::new_v4().simple());
    assert!(
        std::process::Command::new("../scripts/test-recovery")
            .args([w.database.name(), &target])
            .status()
            .unwrap()
            .success()
    );
    w.context.db = sqlx::PgPool::connect_with(w.database.options.clone().database(&target))
        .await
        .unwrap();
    let verifier = w.keys.verifier("authentication-service", "main-x-service");
    w.server = TestServer::new(app::router(&w.context, verifier).unwrap());

    // Check the restored schema before running any migrations or background jobs.
    assert!(
        axa::postgres_sqlx::pending(&w.context.db, &MIGRATOR)
            .await
            .unwrap()
            .is_empty()
    );
    let mut tx = db::begin(&w.context.db, "north").await.unwrap();
    let windows: i64 = sqlx::query_scalar("SELECT count(*) FROM request_windows")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(windows, 0);
    tx.commit().await.unwrap();
    let isolated: bool = sqlx::query_scalar(
        "SELECT bool_and(c.relrowsecurity AND c.relforcerowsecurity)
         FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid
         WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r' AND a.attname = 'tenant'",
    ).fetch_one(&w.context.db).await.unwrap();
    assert!(isolated);
    for (
        index,
        Snapshot {
            requester,
            admin,
            body,
            made,
            case,
            history,
        },
    ) in snapshots.iter().enumerate()
    {
        assert_eq!(w.get(admin, "/api/audit").await, (200, history.clone()));
        assert_eq!(
            w.get(admin, "/api/audit/verify").await,
            (
                200,
                json!({"intact":true,"entries":history.as_array().unwrap().len()})
            )
        );
        assert_eq!(w.get(requester, &snapshots[1 - index].case).await.0, 404);
        let (status, restored) = w.get(admin, case).await;
        assert_eq!(status, 200);
        assert_eq!(restored["form_data"], body["form"]);
        assert_eq!(restored["legal_hold"], true);
        assert_eq!(restored["tasks"].as_array().unwrap().len(), 3);
        let retry = w
            .server
            .post("/api/requests")
            .add_header("authorization", requester)
            .add_header("idempotency-key", "drill")
            .json(body)
            .await;
        assert!(retry.headers().contains_key("idempotent-replayed"));
        assert_eq!(retry.json::<Value>(), *made);
        let next = w.ok(requester, "/api/requests", body.clone()).await;
        assert_eq!(next["number"], 2);
        assert_eq!(w.get(admin, "/api/audit/verify").await.1["intact"], true);
    }
    w.context.db.close().await;
    // Identifiers cannot be bound. The suffix above is generated UUID hex only.
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP DATABASE {target}")))
        .execute(&w.database.pool)
        .await
        .unwrap();
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn removing_a_case_association_preserves_holds_other_relations_and_the_register() {
    let w = world().await;
    w.set_up("acme").await;
    let owner = w.who("owner", "acme", &["access=admin", "dept=hr", "dept=it"]);
    let it = w.who("it", "acme", &["access=admin", "dept=it"]);
    let staff = w.who("staff", "acme", &["dept=it", "dept=hr"]);
    let outside = w.who("outside", "acme", &["access=admin"]);
    let requester = w.who("asker", "acme", &[]);
    let other = w.who(
        "owner",
        "elsewhere",
        &["access=admin", "dept=hr", "dept=it"],
    );
    for (key, department) in [("fault", "it"), ("private", "hr")] {
        w.ok(
            &owner,
            "/api/catalogue",
            json!({"key":key, "name":key, "department":department}),
        )
        .await;
    }
    let request = async |key: &str| {
        let form = if key == "new-starter" {
            json!({"name":"Private"})
        } else {
            json!({})
        };
        let made = w
            .ok(
                &requester,
                "/api/requests",
                json!({"catalogue_key":key,"form": form}),
            )
            .await;
        made["id"].as_str().unwrap().to_owned()
    };
    let origin = request("fault").await;
    let target = request("new-starter").await;
    let hidden = request("private").await;
    let case = format!("/api/cases/{origin}");
    let second = format!("/api/cases/{target}");
    let asset = w
        .ok(
            &owner,
            "/api/assets",
            json!({"tag":"LT-1","name":"Laptop","kind":"computer"}),
        )
        .await;
    let attachment = format!("{case}/assets/{}", asset["id"].as_str().unwrap());
    let link = format!("{case}/links/{target}/caused_by");
    let remove = async |who: &str, path: &str| {
        w.server
            .delete(path)
            .add_header("authorization", who)
            .await
            .status_code()
            .as_u16()
    };
    let hold = async |path: &str, on: bool| {
        let response = w
            .server
            .put(&format!("{path}/legal-hold"))
            .add_header("authorization", &owner)
            .json(&json!({"legal_hold":on}))
            .await;
        assert_eq!(response.status_code(), 200);
    };

    for _ in 0..2 {
        w.ok(
            &staff,
            &format!("{case}/links"),
            json!({"to":target,"relation":"caused_by"}),
        )
        .await;
        w.ok(&staff, &format!("{case}/assets"), json!({"tag":"LT-1"}))
            .await;
    }
    w.ok(&owner, &format!("{second}/assets"), json!({"tag":"LT-1"}))
        .await;
    assert_eq!(w.get(&owner, &case).await.1["links"][0]["can_unlink"], true);
    assert_eq!(
        w.get(&owner, &second).await.1["links"][0]["can_unlink"],
        false
    );
    assert_eq!(w.get(&it, &case).await.1["links"][0]["can_unlink"], false);
    for path in [&link, &attachment] {
        assert_eq!(remove(&staff, path).await, 403);
        assert_eq!(remove(&requester, path).await, 403);
        assert_eq!(remove(&other, path).await, 404);
    }
    assert_eq!(remove(&outside, &attachment).await, 403);
    assert_eq!(
        w.get(&staff, &case).await.1["links"][0]["can_unlink"],
        false
    );
    assert_eq!(remove(&it, &link).await, 403); // task-only access to the target
    assert_eq!(
        remove(&it, &format!("{case}/links/{hidden}/caused_by")).await,
        404
    );
    hold(&case, true).await;
    assert_eq!(remove(&it, &attachment).await, 422);
    assert_eq!(remove(&owner, &link).await, 422);
    // The triggers protect associations independently of the HTTP checks.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    for statement in [
        "DELETE FROM case_links WHERE from_case = $1::uuid",
        "DELETE FROM case_assets WHERE case_id = $1::uuid",
    ] {
        let deleted = sqlx::query(statement)
            .bind(&origin)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert_eq!(deleted.rows_affected(), 0);
    }
    tx.rollback().await.unwrap();
    hold(&case, false).await;
    hold(&second, true).await;
    assert_eq!(remove(&owner, &link).await, 422);
    hold(&second, false).await;

    w.ok(
        &owner,
        &format!("{case}/links"),
        json!({"to":target,"relation":"relates_to"}),
    )
    .await;
    w.ok(
        &owner,
        &format!("{second}/links"),
        json!({"to":origin,"relation":"caused_by"}),
    )
    .await;
    for (who, path) in [(&owner, &link), (&it, &attachment)] {
        let (a, b) = tokio::join!(remove(who, path), remove(who, path));
        assert_eq!((a.min(b), a.max(b)), (200, 422));
    }
    let found = w.get(&owner, &case).await.1;
    assert_eq!(found["assets"], json!([]));
    let links = found["links"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    assert!(
        links
            .iter()
            .any(|l| l["from_case"] == origin && l["relation"] == "relates_to")
    );
    assert!(
        links
            .iter()
            .any(|l| l["from_case"] == target && l["relation"] == "caused_by")
    );
    assert_eq!(
        w.get(&owner, &second).await.1["assets"][0]["id"],
        asset["id"]
    );
    assert_eq!(w.get(&owner, "/api/assets").await.1[0]["id"], asset["id"]);

    let log = w.get(&owner, "/api/audit").await.1;
    for (action, detail) in [
        ("case.linked", json!({"to":target,"relation":"caused_by"})),
        ("case.unlinked", json!({"to":target,"relation":"caused_by"})),
        ("case.asset_added", json!({"asset_id":asset["id"]})),
        ("case.asset_removed", json!({"asset_id":asset["id"]})),
    ] {
        assert_eq!(
            log.as_array()
                .unwrap()
                .iter()
                .filter(|e| e["action"] == action
                    && e["subject"] == origin
                    && e["detail"] == detail)
                .count(),
            1,
            "{action}"
        );
    }
    assert_eq!(w.get(&owner, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn editing_an_asset_preserves_its_id_attachments_and_tenant_isolation() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let admin = w.who("ada", "acme", &["access=admin", "dept=hr", "dept=it"]);
    let staff = w.who("sam", "acme", &["dept=it"]);
    let other = w.who("gus", "globex", &["access=admin"]);

    let first = w
        .ok(
            &admin,
            "/api/assets",
            json!({"tag": "LT-1", "name": "Laptop 1", "kind": "laptop", "owner": "ada"}),
        )
        .await;
    let second = w
        .ok(
            &admin,
            "/api/assets",
            json!({"tag": "LT-2", "name": "Laptop 2", "kind": "laptop"}),
        )
        .await;
    let foreign = w
        .ok(
            &other,
            "/api/assets",
            json!({"tag": "LT-1", "name": "Foreign laptop", "kind": "laptop"}),
        )
        .await;
    let first_id = first["id"].as_str().unwrap();
    let second_id = second["id"].as_str().unwrap();
    let foreign_id = foreign["id"].as_str().unwrap();

    // Attach to a held case to confirm editing the register entry keeps the attachment intact.
    let case = w
        .ok(
            &admin,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "form": {"name": "Al"}}),
        )
        .await;
    let case_path = format!("/api/cases/{}", case["id"].as_str().unwrap());
    w.ok(
        &admin,
        &format!("{case_path}/assets"),
        json!({"tag": "LT-1"}),
    )
    .await;
    let hold = w
        .server
        .put(&format!("{case_path}/legal-hold"))
        .add_header("authorization", &admin)
        .json(&json!({"legal_hold": true}))
        .await;
    assert_eq!(hold.status_code(), 200);

    let edit = async |who: &str, id: &str, body: Value| {
        answer(
            &w.server
                .put(&format!("/api/assets/{id}"))
                .add_header("authorization", who)
                .json(&body)
                .await,
        )
    };
    let updated = json!({
        "tag": " LT-1A ",
        "name": " Workstation 1 ",
        "kind": " desktop ",
        "owner": "  "
    });
    assert_eq!(edit(&staff, first_id, updated.clone()).await.0, 403);
    assert_eq!(edit(&other, first_id, updated.clone()).await.0, 404);
    assert_eq!(edit(&admin, foreign_id, updated.clone()).await.0, 404);
    assert_eq!(edit(&admin, "not-a-uuid", updated.clone()).await.0, 404);
    assert_eq!(
        edit(
            &admin,
            first_id,
            json!({"tag": "  ", "name": "Laptop", "kind": "laptop"})
        )
        .await
        .0,
        422
    );
    assert_eq!(
        edit(
            &admin,
            first_id,
            json!({"tag": "LT-2", "name": "Laptop", "kind": "laptop"})
        )
        .await
        .0,
        422
    );

    // Edit tag, name, kind and clear owner; repeating unchanged values does not add another audit entry.
    assert_eq!(
        edit(&admin, first_id, updated.clone()).await,
        (200, json!({}))
    );
    assert_eq!(edit(&admin, first_id, updated).await, (200, json!({})));

    let (_, acme_assets) = w.get(&admin, "/api/assets").await;
    let edited = acme_assets
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == first_id)
        .unwrap();
    assert_eq!(edited["tag"], "LT-1A");
    assert_eq!(edited["name"], "Workstation 1");
    assert_eq!(edited["kind"], "desktop");
    assert_eq!(edited["owner"], Value::Null);
    assert_ne!(first_id, second_id);

    // Case attachment still points to the same asset id with its updated metadata.
    let (_, seen) = w.get(&admin, &case_path).await;
    assert_eq!(seen["assets"].as_array().unwrap().len(), 1);
    assert_eq!(seen["assets"][0]["id"], first_id);
    assert_eq!(seen["assets"][0]["tag"], "LT-1A");
    assert_eq!(seen["assets"][0]["name"], "Workstation 1");

    // The other tenant's asset is untouched.
    let (_, globex_assets) = w.get(&other, "/api/assets").await;
    assert_eq!(globex_assets[0]["id"], foreign_id);
    assert_eq!(globex_assets[0]["tag"], "LT-1");
    assert_eq!(globex_assets[0]["name"], "Foreign laptop");

    // Retiring hides the asset from default lists and blocks new attachments, while keeping existing ones.
    let retired = json!({
        "tag": "LT-1A",
        "name": "Workstation 1",
        "kind": "desktop",
        "owner": null,
        "retired": true
    });
    assert_eq!(
        edit(&admin, first_id, retired.clone()).await,
        (200, json!({}))
    );
    assert_eq!(edit(&admin, first_id, retired).await, (200, json!({})));
    let (_, active_only) = w.get(&admin, "/api/assets").await;
    assert!(
        !active_only
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == first_id)
    );
    assert_eq!(w.get(&staff, "/api/assets?all=true").await.0, 403);
    let (_, with_retired) = w.get(&admin, "/api/assets?all=true").await;
    assert!(
        with_retired
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == first_id && a["retired"] == true)
    );
    let second_case = w
        .ok(
            &admin,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "form": {"name": "Bea"}}),
        )
        .await;
    let second_case_path = format!("/api/cases/{}", second_case["id"].as_str().unwrap());
    assert_eq!(
        w.post(
            &admin,
            &format!("{second_case_path}/assets"),
            json!({"tag": "LT-1A"})
        )
        .await
        .0,
        422
    );
    // Existing attachment on the held case remains intact.
    let (_, held_seen) = w.get(&admin, &case_path).await;
    assert_eq!(held_seen["assets"][0]["id"], first_id);
    assert_eq!(held_seen["assets"][0]["retired"], true);

    // Reactivating allows attaching again.
    let reactivated = json!({
        "tag": "LT-1A",
        "name": "Workstation 1",
        "kind": "desktop",
        "owner": null,
        "retired": false
    });
    assert_eq!(edit(&admin, first_id, reactivated).await, (200, json!({})));
    w.ok(
        &admin,
        &format!("{second_case_path}/assets"),
        json!({"tag": "LT-1A"}),
    )
    .await;

    let log = w.get(&admin, "/api/audit").await.1;
    assert_eq!(
        log.as_array()
            .unwrap()
            .iter()
            .filter(|e| e["action"] == "asset.updated"
                && e["subject"] == first_id
                && e["detail"] == json!({"tag": "LT-1A", "retired": false}))
            .count(),
        2
    );
    assert_eq!(
        log.as_array()
            .unwrap()
            .iter()
            .filter(|e| e["action"] == "asset.updated"
                && e["subject"] == first_id
                && e["detail"] == json!({"tag": "LT-1A", "retired": true}))
            .count(),
        1
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn editing_a_webhook_keeps_its_secret_and_drops_unsubscribed_outbox_events() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let admin = w.who("ada", "acme", &["access=admin", "dept=hr"]);
    let staff = w.who("sam", "acme", &["dept=hr"]);
    let other = w.who("gus", "globex", &["access=admin"]);

    let made = w
        .ok(
            &admin,
            "/api/webhooks",
            json!({
                "url": "https://hooks.example.org/v1",
                "events": ["case.created", "case.status_changed"]
            }),
        )
        .await;
    let id = made["id"].as_str().unwrap();
    let secret = made["secret"].as_str().unwrap();

    // Queue both a case.created and a case.status_changed event in outbox.
    let case = w
        .ok(
            &admin,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "form": {"name": "Al"}}),
        )
        .await;
    let case_path = format!("/api/cases/{}", case["id"].as_str().unwrap());
    let moved = w
        .server
        .patch(&case_path)
        .add_header("authorization", &admin)
        .json(&json!({"status": "in_progress"}))
        .await;
    assert_eq!(moved.status_code(), 200);

    let edit = async |who: &str, target: &str, body: Value| {
        answer(
            &w.server
                .put(&format!("/api/webhooks/{target}"))
                .add_header("authorization", who)
                .json(&body)
                .await,
        )
    };
    let next = json!({
        "url": " https://hooks.example.org/v2 ",
        "events": ["case.created", "case.created"]
    });
    assert_eq!(edit(&staff, id, next.clone()).await.0, 403);
    assert_eq!(edit(&other, id, next.clone()).await.0, 404);
    assert_eq!(edit(&admin, "not-a-uuid", next.clone()).await.0, 404);
    assert_eq!(
        edit(
            &admin,
            id,
            json!({"url": "ftp://hooks.example.org/v2", "events": ["case.created"]})
        )
        .await
        .0,
        422
    );
    assert_eq!(
        edit(
            &admin,
            id,
            json!({"url": "https://hooks.example.org/v2", "events": []})
        )
        .await
        .0,
        422
    );
    assert_eq!(
        edit(
            &admin,
            id,
            json!({"url": "https://hooks.example.org/v2", "events": ["unknown.event"]})
        )
        .await
        .0,
        422
    );

    assert_eq!(edit(&admin, id, next.clone()).await, (200, json!({})));
    assert_eq!(edit(&admin, id, next).await, (200, json!({})));

    let (_, listed) = w.get(&admin, "/api/webhooks").await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["id"], id);
    assert_eq!(listed[0]["url"], "https://hooks.example.org/v2");
    assert_eq!(listed[0]["events"], json!(["case.created"]));
    assert!(listed[0].get("secret").is_none());

    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    let stored_secret: String =
        sqlx::query_scalar("SELECT secret FROM webhooks WHERE id = $1::uuid")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(stored_secret, secret);
    let queued: Vec<String> = sqlx::query_scalar(
        "SELECT kind FROM outbox WHERE webhook_id = $1::uuid AND delivered_at IS NULL ORDER BY kind",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(queued, ["case.created"]);
    drop(tx);

    let log = w.get(&admin, "/api/audit").await.1;
    assert_eq!(
        log.as_array()
            .unwrap()
            .iter()
            .filter(|e| e["action"] == "webhook.updated"
                && e["subject"] == id
                && e["detail"] == json!({"events": ["case.created"]}))
            .count(),
        1
    );
    assert!(!log.to_string().contains("hooks.example.org"));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn staff_can_list_active_users_without_emails_or_other_tenants() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let staff = w.who("sam", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);
    let other = w.who("gus", "globex", &["access=admin"]);

    w.ok(
        &admin,
        "/scim/v2/Users",
        json!({"userName": "hana", "displayName": "Hana Patel", "emails": [{"value": "hana@acme.example"}]}),
    )
    .await;
    w.ok(
        &admin,
        "/scim/v2/Users",
        json!({"userName": "ada", "displayName": "Ada Lovelace", "emails": [{"value": "ada@acme.example"}]}),
    )
    .await;
    w.ok(
        &admin,
        "/scim/v2/Users",
        json!({"userName": "gone", "displayName": "Gone User", "active": false}),
    )
    .await;
    w.ok(
        &other,
        "/scim/v2/Users",
        json!({"userName": "gus", "displayName": "Gus Foreign"}),
    )
    .await;

    assert_eq!(w.get(&employee, "/api/users").await.0, 403);
    let (status, list) = w.get(&staff, "/api/users").await;
    assert_eq!(status, 200);
    assert_eq!(
        list,
        json!([
            {"user_name": "ada", "display_name": "Ada Lovelace"},
            {"user_name": "hana", "display_name": "Hana Patel"},
        ])
    );
    assert_eq!(
        w.get(&staff, "/api/users?limit=1&offset=1").await.1,
        json!([{"user_name": "hana", "display_name": "Hana Patel"}])
    );
    assert_eq!(w.get(&staff, "/api/users?limit=501").await.0, 422);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn deleting_a_catalogue_item_requires_no_cases_and_protects_restricted_departments() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let outside_admin = w.who("ada", "acme", &["access=admin"]);
    let hr_admin = w.who("hana", "acme", &["access=admin", "dept=hr"]);
    let staff = w.who("sam", "acme", &["dept=it"]);
    let other = w.who("gus", "globex", &["access=admin", "dept=hr"]);

    w.ok(
        &outside_admin,
        "/api/catalogue",
        json!({"key": "temp-it", "name": "Temp IT", "department": "it"}),
    )
    .await;
    w.ok(
        &outside_admin,
        "/api/catalogue",
        json!({"key": "temp-hr", "name": "Temp HR", "department": "hr"}),
    )
    .await;
    w.ok(
        &hr_admin,
        "/api/requests",
        json!({"catalogue_key": "new-starter", "form": {"name": "Al"}}),
    )
    .await;

    let remove = async |who: &str, key: &str| {
        w.server
            .delete(&format!("/api/catalogue/{key}"))
            .add_header("authorization", who)
            .await
            .status_code()
            .as_u16()
    };

    assert_eq!(remove(&staff, "temp-it").await, 403);
    assert_eq!(remove(&other, "temp-it").await, 404);
    assert_eq!(remove(&outside_admin, "missing").await, 404);
    // An admin outside restricted HR gets 403 on both used and unused HR items (no case existence leak).
    assert_eq!(remove(&outside_admin, "new-starter").await, 403);
    assert_eq!(remove(&outside_admin, "temp-hr").await, 403);
    // An admin inside HR gets 422 for the used item and 200 for the unused one.
    assert_eq!(remove(&hr_admin, "new-starter").await, 422);
    assert_eq!(remove(&hr_admin, "temp-hr").await, 200);
    // Unrestricted IT item can be deleted by any admin when unused.
    assert_eq!(remove(&outside_admin, "temp-it").await, 200);
    assert_eq!(remove(&outside_admin, "temp-it").await, 404);

    let (_, listed) = w.get(&outside_admin, "/api/catalogue?all=true").await;
    let keys: Vec<_> = listed
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["key"].as_str())
        .collect();
    assert_eq!(keys, ["new-starter"]);

    let log = w.get(&outside_admin, "/api/audit").await.1;
    assert_eq!(
        log.as_array()
            .unwrap()
            .iter()
            .filter(|e| e["action"] == "catalogue.deleted")
            .count(),
        2
    );
    assert_eq!(
        w.get(&outside_admin, "/api/audit/verify").await.1["intact"],
        true
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn case_access_inspector_explains_visibility_without_leaking_restricted_cases() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let requester = w.who("mo", "acme", &[]);
    let stranger = w.who("sam", "acme", &[]);

    w.ok(
        &admin,
        "/api/workflows",
        json!({"key": "onboard", "name": "Onboarding", "steps": [
            {"key": "approve", "title": "Approve", "department": "hr", "kind": "approval", "approver": "hana"},
            {"key": "laptop", "title": "Laptop", "department": "it", "depends_on": ["approve"]},
        ]}),
    )
    .await;
    let end = (jiff::Timestamp::now() + jiff::SignedDuration::from_hours(4)).to_string();
    let cover = w
        .server
        .put("/api/approval-cover")
        .add_header("authorization", &hr)
        .json(&json!({"department": "hr", "deputy": "deputy-hr", "ends_at": end}))
        .await;
    assert_eq!(cover.status_code(), 200);

    let made = w
        .ok(
            &requester,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "form": {"name": "Ada"}}),
        )
        .await;
    let access_path = format!("/api/cases/{}/access", made["id"].as_str().unwrap());

    // Unseen restricted case returns 404 to strangers and outside administrators.
    assert_eq!(w.get(&stranger, &access_path).await.0, 404);
    assert_eq!(w.get(&admin, &access_path).await.0, 404);
    // Requester and task-only IT agent get 403.
    assert_eq!(w.get(&requester, &access_path).await.0, 403);
    assert_eq!(w.get(&it, &access_path).await.0, 403);

    // Owning HR agent sees the full visibility rules and active cover, and the read is audited.
    let (status, report) = w.get(&hr, &access_path).await;
    assert_eq!(status, 200, "{report}");
    assert_eq!(report["department"], "hr");
    assert_eq!(report["restricted"], true);
    assert_eq!(report["requester"], "mo");
    assert_eq!(report["administrators_see"], false);
    assert_eq!(
        report["task_departments"],
        json!([{"department": "it", "scope": "tasks_only"}])
    );
    assert_eq!(report["active_approval_cover"].as_array().unwrap().len(), 1);
    assert_eq!(report["active_approval_cover"][0]["approver"], "hana");
    assert_eq!(report["active_approval_cover"][0]["deputy"], "deputy-hr");

    // On an unrestricted IT case, an outside administrator can also inspect access.
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "fault", "name": "Fault", "department": "it"}),
    )
    .await;
    let open = w
        .ok(
            &requester,
            "/api/requests",
            json!({"catalogue_key": "fault"}),
        )
        .await;
    let open_access = format!("/api/cases/{}/access", open["id"].as_str().unwrap());
    let (status, open_report) = w.get(&admin, &open_access).await;
    assert_eq!(status, 200);
    assert_eq!(open_report["restricted"], false);
    assert_eq!(open_report["administrators_see"], true);

    let log = w.get(&hr_member(&w), "/api/audit").await.1;
    assert!(log.as_array().unwrap().iter().any(|e| {
        e["action"] == "case.read"
            && e["actor"] == "hana"
            && e["detail"] == json!({"via": "access_inspector"})
    }));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn asset_impact_lists_only_visible_cases_and_masks_restricted_subjects() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);
    let other = w.who("gus", "globex", &["access=admin"]);

    let asset = w
        .ok(
            &admin,
            "/api/assets",
            json!({"tag": "SRV-1", "name": "Core server", "kind": "server"}),
        )
        .await;
    let asset_id = asset["id"].as_str().unwrap();
    let path = format!("/api/assets/{asset_id}/cases");

    let hr_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "Confidential HR matter", "form": {"name": "Al"}}),
        )
        .await;
    w.ok(
        &hr,
        &format!("/api/cases/{}/assets", hr_case["id"].as_str().unwrap()),
        json!({"tag": "SRV-1"}),
    )
    .await;

    assert_eq!(w.get(&employee, &path).await.0, 403);
    assert_eq!(w.get(&other, &path).await.0, 404);
    assert_eq!(w.get(&admin, "/api/assets/not-a-uuid/cases").await.0, 404);
    // Outside admin cannot see the restricted HR case attached to SRV-1.
    assert_eq!(w.get(&admin, &path).await, (200, json!([])));
    // HR owning agent sees the full subject.
    let (status, hr_list) = w.get(&hr, &path).await;
    assert_eq!(status, 200);
    assert_eq!(hr_list.as_array().unwrap().len(), 1);
    assert_eq!(hr_list[0]["subject"], "Confidential HR matter");
    // IT has a task on the restricted HR case, so sees it with the masked catalogue name.
    let (status, it_list) = w.get(&it, &path).await;
    assert_eq!(status, 200);
    assert_eq!(it_list.as_array().unwrap().len(), 1);
    assert_eq!(it_list[0]["subject"], "New starter");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn satisfaction_surveys_suppress_small_groups_and_never_expose_individual_scores() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin", "dept=it"]);
    let requester = w.who("mo", "acme", &[]);
    let stranger = w.who("sam", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "fault", "name": "Fault", "department": "it"}),
    )
    .await;

    let mut ids = Vec::new();
    for i in 0..5 {
        let made = w
            .ok(
                &requester,
                "/api/requests",
                json!({"catalogue_key": "fault", "subject": format!("Issue {i}")}),
            )
            .await;
        let id = made["id"].as_str().unwrap().to_owned();
        if i == 0 {
            // Open case cannot be rated yet.
            assert_eq!(
                w.post(
                    &requester,
                    &format!("/api/cases/{id}/satisfaction"),
                    json!({"rating": 5})
                )
                .await
                .0,
                422
            );
        }
        let moved = w
            .server
            .patch(&format!("/api/cases/{id}"))
            .add_header("authorization", &admin)
            .json(&json!({"status": "resolved"}))
            .await;
        assert_eq!(moved.status_code(), 200);
        ids.push(id);
    }

    let first = format!("/api/cases/{}/satisfaction", ids[0]);
    assert_eq!(w.post(&stranger, &first, json!({"rating": 5})).await.0, 404);
    assert_eq!(w.post(&admin, &first, json!({"rating": 5})).await.0, 403);
    assert_eq!(
        w.post(&requester, &first, json!({"rating": 6})).await.0,
        422
    );

    // First 4 ratings: department summary suppresses count and average as null.
    for (id, rating) in ids[..4].iter().zip([5, 4, 5, 3]) {
        assert_eq!(
            w.post(
                &requester,
                &format!("/api/cases/{id}/satisfaction"),
                json!({"rating": rating})
            )
            .await,
            (200, json!({}))
        );
    }
    assert_eq!(
        w.post(&requester, &first, json!({"rating": 1})).await.0,
        422
    );
    assert_eq!(
        w.get(&requester, &format!("/api/cases/{}", ids[0])).await.1["satisfaction_rated"],
        true
    );
    assert!(
        w.get(&admin, &format!("/api/cases/{}", ids[0]))
            .await
            .1
            .get("satisfaction_rated")
            .is_none()
    );
    let (_, suppressed) = w.get(&admin, "/api/analytics/summary").await;
    assert_eq!(
        suppressed["departments"][0]["satisfaction_responses"],
        Value::Null
    );
    assert_eq!(
        suppressed["departments"][0]["satisfaction_average"],
        Value::Null
    );

    // 5th rating reaches the threshold (5) and reveals the aggregate average (21 / 5 = 4.2).
    assert_eq!(
        w.post(
            &requester,
            &format!("/api/cases/{}/satisfaction", ids[4]),
            json!({"rating": 4})
        )
        .await,
        (200, json!({}))
    );
    let (_, summary) = w.get(&admin, "/api/analytics/summary").await;
    assert_eq!(summary["departments"][0]["satisfaction_responses"], 5);
    assert_eq!(summary["departments"][0]["satisfaction_average"], 4.2);

    // Audit records the event without individual rating scores.
    let log = w.get(&admin, "/api/audit").await.1;
    let recorded: Vec<_> = log
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["action"] == "case.satisfaction_recorded")
        .collect();
    assert_eq!(recorded.len(), 5);
    assert!(recorded.iter().all(|e| e["detail"] == json!({})));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn knowledge_articles_can_be_edited_unpublished_and_republished_by_department_staff() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);
    let other = w.who("gus", "globex", &["access=admin"]);

    let made = w
        .ok(
            &hr,
            "/api/knowledge",
            json!({"department": "hr", "title": "Leave policy", "body": "Request via HR portal."}),
        )
        .await;
    let id = made["id"].as_str().unwrap();
    let path = format!("/api/knowledge/{id}");

    let edit = async |who: &str, body: Value| {
        answer(
            &w.server
                .put(&path)
                .add_header("authorization", who)
                .json(&body)
                .await,
        )
    };
    let draft = json!({
        "department": "hr",
        "title": "Updated leave policy",
        "body": "Request at least two weeks ahead.",
        "published": false
    });
    assert_eq!(edit(&it, draft.clone()).await.0, 403);
    assert_eq!(edit(&employee, draft.clone()).await.0, 403);
    assert_eq!(edit(&other, draft.clone()).await.0, 404);
    assert_eq!(
        edit(&hr, json!({"department": "hr", "title": "  ", "body": "x"}))
            .await
            .0,
        422
    );

    // Unpublish and edit; repeat unchanged without adding another audit entry.
    assert_eq!(edit(&hr, draft.clone()).await, (200, json!({})));
    assert_eq!(edit(&hr, draft).await, (200, json!({})));

    // Unpublished article is hidden from public list and self-service assistant, and ?all=true is staff-only.
    assert_eq!(w.get(&employee, "/api/knowledge").await.1, json!([]));
    assert_eq!(w.get(&employee, "/api/knowledge?all=true").await.0, 403);
    // IT does not own the unpublished HR draft, so ?all=true does not show it to IT.
    assert_eq!(w.get(&it, "/api/knowledge?all=true").await.1, json!([]));
    // HR sees the unpublished draft with ?all=true; an administrator outside this restricted
    // department does not.
    assert_eq!(
        w.get(&hr, "/api/knowledge?all=true").await.1[0]["title"],
        "Updated leave policy"
    );
    assert_eq!(w.get(&admin, "/api/knowledge?all=true").await.1, json!([]));
    let assist = w
        .ok(&employee, "/api/assist", json!({"message": "leave policy"}))
        .await;
    assert_eq!(assist["articles"], json!([]));

    // Republish as HR (the draft is not there for an outside administrator) and verify it appears again.
    let republished = json!({
        "department": "hr",
        "title": "Updated leave policy",
        "body": "Request at least two weeks ahead.",
        "published": true
    });
    assert_eq!(edit(&admin, republished.clone()).await.0, 404);
    assert_eq!(edit(&hr, republished).await, (200, json!({})));
    assert_eq!(
        w.get(&employee, "/api/knowledge").await.1[0]["title"],
        "Updated leave policy"
    );

    let log = w.get(&admin, "/api/audit").await.1;
    let updates: Vec<_> = log
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["action"] == "article.updated" && e["subject"] == id)
        .collect();
    assert_eq!(updates.len(), 2);
    assert!(!log.to_string().contains("two weeks ahead"));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn agent_macros_crud_and_atomic_resolve_with_resolution_note() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let employee = w.who("bob", "acme", &[]);
    let other = w.who("gus", "globex", &["access=admin"]);

    assert_eq!(w.get(&employee, "/api/macros").await.0, 403);
    let created = w
        .ok(
            &it,
            "/api/macros",
            json!({
                "department": "it",
                "name": "Password reset complete",
                "body": "Your password has been reset. Please sign in again.",
                "target_status": "resolved",
                "internal": false
            }),
        )
        .await;
    let macro_id = created["id"].as_str().unwrap();
    // Duplicate name in same department is 422.
    assert_eq!(
        w.post(
            &it,
            "/api/macros",
            json!({
                "department": "it",
                "name": "Password reset complete",
                "body": "Duplicate"
            }),
        )
        .await
        .0,
        422
    );
    // Other department cannot see IT's macro or edit it; other tenant sees 404.
    assert_eq!(w.get(&hr, "/api/macros").await.1, json!([]));
    assert_eq!(
        w.get(&it, "/api/macros").await.1.as_array().unwrap().len(),
        1
    );
    let edit_path = format!("/api/macros/{macro_id}");
    assert_eq!(
        w.server
            .put(&edit_path)
            .add_header("authorization", &other)
            .json(&json!({"department": "it", "name": "X", "body": "Y"}))
            .await
            .status_code(),
        404
    );
    assert_eq!(
        w.server
            .put(&edit_path)
            .add_header("authorization", &hr)
            .json(&json!({"department": "it", "name": "X", "body": "Y"}))
            .await
            .status_code(),
        403
    );
    assert_eq!(
        w.server
            .put(&edit_path)
            .add_header("authorization", &it)
            .json(&json!({
                "department": "it",
                "name": "Password reset done",
                "body": "Reset complete.",
                "target_status": "resolved",
                "internal": false
            }))
            .await
            .status_code(),
        200
    );

    // Atomic one-click resolve with resolution_note.
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "pw", "name": "Password help", "department": "it", "kind": "incident"}),
    )
    .await;
    let case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "pw", "subject": "Locked out"}),
        )
        .await;
    let case_id = case["id"].as_str().unwrap();
    let case_path = format!("/api/cases/{case_id}");
    // resolution_note without status=resolved is 422.
    assert_eq!(
        w.server
            .patch(&case_path)
            .add_header("authorization", &it)
            .json(&json!({"status": "in_progress", "resolution_note": "Nope"}))
            .await
            .status_code(),
        422
    );
    // Resolve with resolution_note atomically sets status and posts a public comment.
    assert_eq!(
        w.server
            .patch(&case_path)
            .add_header("authorization", &it)
            .json(&json!({"status": "resolved", "resolution_note": "Reset complete."}))
            .await
            .status_code(),
        200
    );
    let shown = w.get(&employee, &case_path).await.1;
    assert_eq!(shown["status"], "resolved");
    assert_eq!(shown["comments"][0]["body"], "Reset complete.");
    assert_eq!(shown["comments"][0]["internal"], false);

    // Only administrators can delete macros; verify audit chain intact without macro body leakage.
    assert_eq!(
        w.server
            .delete(&edit_path)
            .add_header("authorization", &it)
            .await
            .status_code(),
        403
    );
    assert_eq!(
        w.server
            .delete(&edit_path)
            .add_header("authorization", &admin)
            .await
            .status_code(),
        200
    );
    assert_eq!(w.get(&it, "/api/macros").await.1, json!([]));
    let log = w.get(&admin, "/api/audit").await.1;
    assert!(!log.to_string().contains("Reset complete."));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn major_incident_broadcasts_updates_and_optionally_resolves_linked_children() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "outage", "name": "Service outage", "department": "it", "kind": "incident"}),
    )
    .await;
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "laptop", "name": "Laptop", "department": "it", "kind": "request"}),
    )
    .await;
    let req_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "laptop", "subject": "New laptop"}),
        )
        .await;
    let req_id = req_case["id"].as_str().unwrap();
    // Non-incident cannot be marked major.
    assert_eq!(
        w.server
            .patch(&format!("/api/cases/{req_id}"))
            .add_header("authorization", &it)
            .json(&json!({"major_incident": true}))
            .await
            .status_code(),
        422
    );

    let parent = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "outage", "subject": "Email down"}),
        )
        .await;
    let child = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "outage", "subject": "Cannot send mail"}),
        )
        .await;
    let hr_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "Private HR", "form": {"name": "Al"}}),
        )
        .await;
    let parent_id = parent["id"].as_str().unwrap();
    let child_id = child["id"].as_str().unwrap();
    let hr_id = hr_case["id"].as_str().unwrap();

    // Link child and HR case to parent (using a dual-department agent for the cross-department link).
    let both = w.who("kim", "acme", &["dept=it", "dept=hr"]);
    w.ok(
        &it,
        &format!("/api/cases/{child_id}/links"),
        json!({"to": parent_id, "relation": "caused_by"}),
    )
    .await;
    w.ok(
        &both,
        &format!("/api/cases/{parent_id}/links"),
        json!({"to": hr_id, "relation": "relates_to"}),
    )
    .await;

    // Broadcast fails before major_incident is enabled.
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{parent_id}/broadcast"),
            json!({"body": "Investigating"})
        )
        .await
        .0,
        422
    );

    // Enable major_incident on parent.
    assert_eq!(
        w.server
            .patch(&format!("/api/cases/{parent_id}"))
            .add_header("authorization", &it)
            .json(&json!({"major_incident": true}))
            .await
            .status_code(),
        200
    );
    // Broadcast update + resolve eligible children owned by IT (never touches HR case).
    let (status, result) = w
        .post(
            &it,
            &format!("/api/cases/{parent_id}/broadcast"),
            json!({"body": "Mail service restored.", "resolve_children": true}),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(
        result,
        json!({"children_updated": 1, "children_resolved": 1})
    );

    let child_detail = w.get(&employee, &format!("/api/cases/{child_id}")).await.1;
    assert_eq!(child_detail["status"], "resolved");
    assert_eq!(
        child_detail["comments"][0]["body"],
        "Mail service restored."
    );
    let hr_detail = w.get(&hr, &format!("/api/cases/{hr_id}")).await.1;
    assert_eq!(hr_detail["comments"], json!([]));

    let log = w.get(&admin, "/api/audit").await.1;
    assert!(!log.to_string().contains("Mail service restored."));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn starter_packs_install_idempotently_and_open_sml_and_foi_cases() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let employee = w.who("bob", "acme", &[]);
    let legal = w.who("leila", "acme", &["dept=legal"]);

    // Non-admin cannot list or install starter packs.
    assert_eq!(w.get(&employee, "/api/starter-packs").await.0, 403);
    assert_eq!(
        w.post(&employee, "/api/starter-packs/hr/apply", json!({}))
            .await
            .0,
        403
    );
    assert_eq!(
        w.post(&admin, "/api/starter-packs/unknown/apply", json!({}))
            .await
            .0,
        404
    );

    let (_, list) = w.get(&admin, "/api/starter-packs").await;
    assert_eq!(list.as_array().unwrap().len(), 5);

    // Install HR (SML) and Legal (FOI) packs.
    let hr_res = w.ok(&admin, "/api/starter-packs/hr/apply", json!({})).await;
    assert_eq!(hr_res["departments_created"], 1); // facilities is new; hr and it already exist
    assert_eq!(hr_res["workflows_created"], 2);
    assert_eq!(hr_res["catalogue_created"], 3);

    // Re-applying is idempotent and creates nothing new.
    let repeat = w.ok(&admin, "/api/starter-packs/hr/apply", json!({})).await;
    assert_eq!(
        repeat,
        json!({"key": "hr", "departments_created": 0, "workflows_created": 0, "catalogue_created": 0})
    );

    let legal_res = w
        .ok(&admin, "/api/starter-packs/legal/apply", json!({}))
        .await;
    assert_eq!(legal_res["departments_created"], 1);
    assert_eq!(legal_res["workflows_created"], 1);
    assert_eq!(legal_res["catalogue_created"], 3);

    // Submitting a starter onboarding case spawns cross-department tasks (HR -> IT & Facilities).
    let starter = w
        .ok(
            &employee,
            "/api/requests",
            json!({
                "catalogue_key": "hr-starter",
                "subject": "Onboard Priya",
                "form": {"person": "Priya Patel", "start_date": "2027-02-01", "site": "Cardiff"}
            }),
        )
        .await;
    let starter_detail = w
        .get(
            &employee,
            &format!("/api/cases/{}", starter["id"].as_str().unwrap()),
        )
        .await
        .1;
    assert_eq!(starter_detail["tasks"].as_array().unwrap().len(), 3);

    // Submitting an FOI case is restricted to Legal and gets a resolve_due target.
    let foi = w
        .ok(
            &employee,
            "/api/requests",
            json!({
                "catalogue_key": "legal-foi",
                "subject": "FOI 2027-01",
                "form": {"applicant": "Citizen A", "scope": "Contract spend"}
            }),
        )
        .await;
    let foi_id = foi["id"].as_str().unwrap();
    // Outside admin cannot see the restricted Legal FOI case.
    assert_eq!(w.get(&admin, &format!("/api/cases/{foi_id}")).await.0, 404);
    let foi_detail = w.get(&legal, &format!("/api/cases/{foi_id}")).await.1;
    assert_eq!(foi_detail["restricted"], true);
    assert!(foi_detail["resolve_due"].is_string());

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn operational_safety_hazard_scoring_and_critical_resolution_gate() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "chg", "name": "Power switchover", "department": "it", "kind": "change"}),
    )
    .await;
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "req", "name": "Mouse", "department": "it", "kind": "request"}),
    )
    .await;
    let req_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "req", "subject": "New mouse"}),
        )
        .await;
    let chg_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "chg", "subject": "Generator cutover"}),
        )
        .await;
    let req_id = req_case["id"].as_str().unwrap();
    let chg_id = chg_case["id"].as_str().unwrap();
    let hazard_path = format!("/api/cases/{chg_id}/hazard");

    assert_eq!(
        w.server
            .put(&format!("/api/cases/{req_id}/hazard"))
            .add_header("authorization", &it)
            .json(&json!({"likelihood": 2, "severity": 2}))
            .await
            .status_code(),
        422
    );
    assert_eq!(
        w.server
            .put(&hazard_path)
            .add_header("authorization", &employee)
            .json(&json!({"likelihood": 2, "severity": 2}))
            .await
            .status_code(),
        403
    );
    assert_eq!(
        w.server
            .put(&hazard_path)
            .add_header("authorization", &it)
            .json(&json!({"likelihood": 6, "severity": 3}))
            .await
            .status_code(),
        422
    );

    let saved = answer(
        &w.server
            .put(&hazard_path)
            .add_header("authorization", &it)
            .json(&json!({
                "likelihood": 4,
                "severity": 5,
                "summary": "Clinical ward backup power risk; dual electrician sign-off required."
            }))
            .await,
    );
    assert_eq!(
        saved,
        (
            200,
            json!({"likelihood": 4, "severity": 5, "score": 20, "band": "critical"})
        )
    );

    let case_path = format!("/api/cases/{chg_id}");
    assert_eq!(
        w.server
            .patch(&case_path)
            .add_header("authorization", &it)
            .json(&json!({"status": "resolved"}))
            .await
            .status_code(),
        422
    );
    assert_eq!(
        w.server
            .patch(&case_path)
            .add_header("authorization", &it)
            .json(&json!({"status": "resolved", "resolution_note": "Cutover verified on both feeders."}))
            .await
            .status_code(),
        200
    );

    let log = w.get(&admin, "/api/audit").await.1;
    assert!(!log.to_string().contains("Clinical ward backup power"));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn knowledge_feedback_and_stale_review_queue() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let employee = w.who("bob", "acme", &[]);

    // Invalid date returns 422.
    assert_eq!(
        w.post(
            &it,
            "/api/knowledge",
            json!({"department": "it", "title": "Bad date", "body": "x", "review_due_at": "not-a-date"})
        )
        .await
        .0,
        422
    );

    let stale = w
        .ok(
            &it,
            "/api/knowledge",
            json!({"department": "it", "title": "VPN setup", "body": "Use WireGuard.", "review_due_at": "2020-01-01"}),
        )
        .await;
    let fresh = w
        .ok(
            &it,
            "/api/knowledge",
            json!({"department": "it", "title": "Printer guide", "body": "Floor 2.", "review_due_at": "2099-01-01"}),
        )
        .await;
    let stale_id = stale["id"].as_str().unwrap();
    let _fresh_id = fresh["id"].as_str().unwrap();

    // Stale queue is staff-only and scoped to own departments (or admin).
    assert_eq!(w.get(&employee, "/api/knowledge?stale=true").await.0, 403);
    assert_eq!(w.get(&hr, "/api/knowledge?stale=true").await.1, json!([]));
    let (_, it_stale) = w.get(&it, "/api/knowledge?stale=true").await;
    assert_eq!(it_stale.as_array().unwrap().len(), 1);
    assert_eq!(it_stale[0]["title"], "VPN setup");

    // Any employee can vote helpful / not helpful (updatable, no double-counting).
    let fb_path = format!("/api/knowledge/{stale_id}/feedback");
    assert_eq!(
        w.post(&employee, &fb_path, json!({"helpful": true})).await,
        (200, json!({"helpful_yes": 1, "helpful_no": 0}))
    );
    assert_eq!(
        w.post(&employee, &fb_path, json!({"helpful": false})).await,
        (200, json!({"helpful_yes": 0, "helpful_no": 1}))
    );
    assert_eq!(
        w.post(&hr, &fb_path, json!({"helpful": true})).await,
        (200, json!({"helpful_yes": 1, "helpful_no": 1}))
    );

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn asset_facilities_and_clearance_fields_round_trip() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);

    let made = w
        .ok(
            &admin,
            "/api/assets",
            json!({
                "tag": "MRI-01",
                "name": "3T MRI Scanner",
                "kind": "clinical_equipment",
                "site": "Cardiff Hospital",
                "building": "Radiology Wing",
                "maintenance_window": "Sun 02:00-06:00",
                "access_clearance": "RF-shielded escort required"
            }),
        )
        .await;
    let id = made["id"].as_str().unwrap();
    let (_, list) = w.get(&admin, "/api/assets").await;
    assert_eq!(list[0]["site"], "Cardiff Hospital");
    assert_eq!(list[0]["building"], "Radiology Wing");
    assert_eq!(list[0]["maintenance_window"], "Sun 02:00-06:00");
    assert_eq!(list[0]["access_clearance"], "RF-shielded escort required");

    assert_eq!(
        w.server
            .put(&format!("/api/assets/{id}"))
            .add_header("authorization", &admin)
            .json(&json!({
                "tag": "MRI-01",
                "name": "3T MRI Scanner",
                "kind": "clinical_equipment",
                "site": "Cardiff Hospital",
                "building": "Imaging Annex",
                "maintenance_window": "Sun 01:00-05:00",
                "access_clearance": "Level 2 clinical clearance"
            }))
            .await
            .status_code(),
        200
    );
    let (_, updated) = w.get(&admin, "/api/assets").await;
    assert_eq!(updated[0]["building"], "Imaging Annex");
    assert_eq!(updated[0]["access_clearance"], "Level 2 clinical clearance");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn analytics_trends_handoffs_and_export_suppress_restricted_departments() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-help", "name": "IT help", "department": "it"}),
    )
    .await;
    w.ok(
        &employee,
        "/api/requests",
        json!({"catalogue_key": "it-help", "subject": "Monitor"}),
    )
    .await;
    let hr_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "Restricted HR", "form": {"name": "Al"}}),
        )
        .await;
    w.ok(
        &hr,
        &format!(
            "/api/cases/{}/tasks/approve",
            hr_case["id"].as_str().unwrap()
        ),
        json!({"decision": "approve", "note": "ok"}),
    )
    .await;

    assert_eq!(w.get(&employee, "/api/analytics/trends").await.0, 403);
    assert_eq!(w.get(&employee, "/api/analytics/export").await.0, 403);
    assert_eq!(w.get(&admin, "/api/analytics/trends?days=0").await.0, 422);
    assert_eq!(
        w.get(&admin, "/api/analytics/export?format=xml").await.0,
        422
    );

    // Admin outside HR sees IT trend only (1 opened), not restricted HR.
    let (status, admin_trends) = w
        .get(&admin, "/api/analytics/trends?days=30&bucket=day")
        .await;
    assert_eq!(status, 200);
    assert_eq!(admin_trends["series"][0]["opened"], 1);
    assert_eq!(admin_trends["handoffs"], json!([]));

    // HR sees its own completed approval task in handoffs.
    let (status, hr_trends) = w.get(&hr, "/api/analytics/trends?days=30").await;
    assert_eq!(status, 200);
    assert_eq!(hr_trends["handoffs"][0]["department"], "hr");
    assert_eq!(hr_trends["handoffs"][0]["tasks_completed"], 1);

    // CSV export for IT-only staff contains IT and never HR.
    let csv_resp = w
        .server
        .get("/api/analytics/export?format=csv")
        .add_header("authorization", &it)
        .await;
    assert_eq!(csv_resp.status_code(), 200);
    let csv = csv_resp.text();
    assert!(csv.contains("department,total,open"));
    assert!(csv.contains("it,1,1"));
    assert!(!csv.contains("hr,"));

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn postgres_full_text_search_respects_rls_and_never_leaks_restricted_cases() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);
    let other = w.who("gus", "globex", &["access=admin"]);

    w.ok(
        &it,
        "/api/knowledge",
        json!({"department": "it", "title": "VPN WireGuard Guide", "body": "Connect securely."}),
    )
    .await;
    w.ok(
        &employee,
        "/api/requests",
        json!({
            "catalogue_key": "new-starter",
            "subject": "Confidential WireGuard grievance",
            "form": {"name": "Al"}
        }),
    )
    .await;

    assert_eq!(w.get(&employee, "/api/search?q=").await.0, 422);
    assert_eq!(w.get(&employee, "/api/search?q=vpn&limit=99").await.0, 422);

    // IT has a task on the restricted HR case, but MUST NOT find its private subject via search.
    let (status, it_res) = w.get(&it, "/api/search?q=WireGuard").await;
    assert_eq!(status, 200);
    assert_eq!(it_res["articles"].as_array().unwrap().len(), 1);
    assert_eq!(it_res["cases"], json!([]));

    // Outside admin also must not find the restricted HR case.
    assert_eq!(
        w.get(&admin, "/api/search?q=grievance").await.1["cases"],
        json!([])
    );

    // HR owning department and the requester DO find it.
    assert_eq!(
        w.get(&hr, "/api/search?q=grievance").await.1["cases"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        w.get(&employee, "/api/search?q=grievance").await.1["cases"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Other tenant sees nothing (forced RLS).
    let (_, other_res) = w.get(&other, "/api/search?q=WireGuard").await;
    assert_eq!(other_res["articles"], json!([]));
    assert_eq!(other_res["cases"], json!([]));
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn statutory_multilingual_parity_tracks_stale_translations_and_parity_analytics() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    // Configure en / cy bilingual pair.
    assert_eq!(
        w.server
            .put("/api/languages")
            .add_header("authorization", &employee)
            .json(&json!({"primary_language": "en", "secondary_language": "cy"}))
            .await
            .status_code(),
        403
    );
    assert_eq!(
        w.server
            .put("/api/languages")
            .add_header("authorization", &admin)
            .json(&json!({"primary_language": "en", "secondary_language": "en"}))
            .await
            .status_code(),
        422
    );
    assert_eq!(
        w.server
            .put("/api/languages")
            .add_header("authorization", &admin)
            .json(&json!({"primary_language": "en", "secondary_language": "cy"}))
            .await
            .status_code(),
        200
    );
    assert_eq!(
        w.get(&employee, "/api/languages").await,
        (
            200,
            json!({"primary_language": "en", "secondary_language": "cy"})
        )
    );

    // Bilingual knowledge article: editing primary text automatically marks translation stale.
    let made = w
        .ok(
            &it,
            "/api/knowledge",
            json!({
                "department": "it",
                "title": "Password reset",
                "body": "Use the portal.",
                "secondary_title": "Ailosod cyfrinair",
                "secondary_body": "Defnyddiwch y porth."
            }),
        )
        .await;
    let article_id = made["id"].as_str().unwrap();
    let art_path = format!("/api/knowledge/{article_id}");
    assert_eq!(
        w.server
            .put(&art_path)
            .add_header("authorization", &it)
            .json(&json!({
                "department": "it",
                "title": "Password reset v2",
                "body": "Use the updated portal."
            }))
            .await
            .status_code(),
        200
    );
    let (_, after_primary) = w.get(&it, "/api/knowledge").await;
    assert_eq!(after_primary[0]["translation_stale"], true);
    // Updating the secondary translation clears translation_stale.
    assert_eq!(
        w.server
            .put(&art_path)
            .add_header("authorization", &it)
            .json(&json!({
                "department": "it",
                "title": "Password reset v2",
                "body": "Use the updated portal.",
                "secondary_title": "Ailosod cyfrinair v2",
                "secondary_body": "Defnyddiwch y porth newydd."
            }))
            .await
            .status_code(),
        200
    );
    let (_, after_secondary) = w.get(&it, "/api/knowledge").await;
    assert_eq!(after_secondary[0]["translation_stale"], false);

    // Language parity analytics: 5 en, 5 cy (reported), 2 fr (suppressed k < 5).
    // Also verify bilingual catalogue item parity, stale detection, and secondary-language search.
    w.ok(
        &admin,
        "/api/catalogue",
        json!({
            "key": "help",
            "name": "Help",
            "description": "General IT help",
            "secondary_name": "Cymorth",
            "secondary_description": "Cymorth TG cyffredinol",
            "department": "it"
        }),
    )
    .await;
    // Updating primary description without touching secondary text marks translation stale.
    w.ok(
        &admin,
        "/api/catalogue",
        json!({
            "key": "help",
            "name": "Help Desk",
            "description": "Updated IT help",
            "department": "it"
        }),
    )
    .await;
    let (_, cat_stale) = w.get(&admin, "/api/catalogue").await;
    let help_item = cat_stale
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["key"] == "help")
        .unwrap();
    assert_eq!(help_item["secondary_name"], "Cymorth");
    assert_eq!(help_item["translation_stale"], true);
    // Updating secondary translation clears translation_stale and is searchable by secondary term.
    w.ok(
        &admin,
        "/api/catalogue",
        json!({
            "key": "help",
            "name": "Help Desk",
            "description": "Updated IT help",
            "secondary_name": "Desg Gymorth",
            "secondary_description": "Cymorth TG diwygiedig",
            "department": "it"
        }),
    )
    .await;
    let (_, cat_fresh) = w.get(&admin, "/api/catalogue").await;
    let help_fresh = cat_fresh
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["key"] == "help")
        .unwrap();
    assert_eq!(help_fresh["translation_stale"], false);
    let (_, cy_search) = w.get(&employee, "/api/search?q=Gymorth").await;
    assert_eq!(cy_search["catalogue"][0]["key"], "help");
    assert_eq!(cy_search["catalogue"][0]["secondary_name"], "Desg Gymorth");
    for (lang, count) in [("en", 5), ("cy", 5), ("fr", 2)] {
        for i in 0..count {
            w.ok(
                &employee,
                "/api/requests",
                json!({"catalogue_key": "help", "subject": format!("{lang} {i}"), "language": lang}),
            )
            .await;
        }
    }
    let (status, parity) = w.get(&admin, "/api/analytics/language-parity").await;
    assert_eq!(status, 200);
    let langs = parity["languages"].as_array().unwrap();
    let find = |code: &str| langs.iter().find(|l| l["language"] == code).unwrap();
    assert_eq!(find("en")["suppressed"], false);
    assert_eq!(find("en")["total"], 5);
    assert_eq!(find("cy")["suppressed"], false);
    assert_eq!(find("cy")["total"], 5);
    assert_eq!(find("fr")["suppressed"], true);
    assert_eq!(find("fr")["total"], Value::Null);

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn agents_can_spawn_independent_subcases_linked_to_parent() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "laptop-order", "name": "Laptop order", "department": "it"}),
    )
    .await;
    let parent = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "Onboard Sam", "form": {"name": "Sam"}}),
        )
        .await;
    let parent_id = parent["id"].as_str().unwrap();
    let sub_path = format!("/api/cases/{parent_id}/subcases");

    // Requester and non-owning IT agent cannot spawn subcases from an HR case.
    assert_eq!(
        w.post(
            &employee,
            &sub_path,
            json!({"catalogue_key": "laptop-order", "subject": "Provision laptop"})
        )
        .await
        .0,
        403
    );
    assert_eq!(
        w.post(
            &it,
            &sub_path,
            json!({"catalogue_key": "laptop-order", "subject": "Provision laptop"})
        )
        .await
        .0,
        403
    );

    // HR owning agent spawns an independent IT sub-case.
    let child = w
        .ok(
            &hr,
            &sub_path,
            json!({"catalogue_key": "laptop-order", "subject": "Provision laptop for new starter"}),
        )
        .await;
    let child_id = child["id"].as_str().unwrap();
    let child_detail = w.get(&it, &format!("/api/cases/{child_id}")).await.1;
    assert_eq!(child_detail["department"], "it");
    assert_eq!(child_detail["channel"], "api");
    assert_eq!(child_detail["links"][0]["to_case"], parent_id);
    assert_eq!(child_detail["links"][0]["relation"], "caused_by");

    let parent_detail = w.get(&hr, &format!("/api/cases/{parent_id}")).await.1;
    assert_eq!(parent_detail["links"][0]["from_case"], child_id);
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn ola_policies_set_internal_task_targets_and_report_handoff_breaches() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    assert_eq!(
        w.server
            .put("/api/ola-policies")
            .add_header("authorization", &it)
            .json(&json!({"department": "it", "priority": "normal", "target_minutes": 120}))
            .await
            .status_code(),
        403
    );
    assert_eq!(
        w.server
            .put("/api/ola-policies")
            .add_header("authorization", &admin)
            .json(&json!({"department": "it", "priority": "normal", "target_minutes": 0}))
            .await
            .status_code(),
        422
    );
    for (dept, mins) in [("hr", 60), ("it", 120)] {
        assert_eq!(
            w.server
                .put("/api/ola-policies")
                .add_header("authorization", &admin)
                .json(&json!({"department": dept, "priority": "normal", "target_minutes": mins}))
                .await
                .status_code(),
            200
        );
    }
    assert_eq!(
        w.get(&admin, "/api/ola-policies")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Open onboarding case: HR approval task starts ready and gets ola_due_at immediately.
    let case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "OLA starter", "form": {"name": "Jo"}}),
        )
        .await;
    let case_id = case["id"].as_str().unwrap();
    let detail = w.get(&hr, &format!("/api/cases/{case_id}")).await.1;
    let approve = detail["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["key"] == "approve")
        .unwrap();
    let setup = detail["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["key"] == "laptop")
        .unwrap();
    assert!(approve["ola_due_at"].is_string());
    assert!(setup["ola_due_at"].is_null());

    // Completing HR approval releases IT task and stamps its OLA deadline.
    w.ok(
        &hr,
        &format!("/api/cases/{case_id}/tasks/approve"),
        json!({"decision": "approve", "note": "approved"}),
    )
    .await;
    let after = w.get(&hr, &format!("/api/cases/{case_id}")).await.1;
    let setup_after = after["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["key"] == "laptop")
        .unwrap();
    assert!(setup_after["ola_due_at"].is_string());

    let (_, hr_trends) = w.get(&hr, "/api/analytics/trends?days=30").await;
    assert_eq!(hr_trends["handoffs"][0]["ola_targeted"], 1);
    assert_eq!(hr_trends["handoffs"][0]["ola_breached"], 0);
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn asset_dependencies_track_impact_and_refuse_cycles() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    let web = w
        .ok(
            &admin,
            "/api/assets",
            json!({"tag": "WEB-1", "name": "Portal Web", "kind": "service"}),
        )
        .await;
    let db = w
        .ok(
            &admin,
            "/api/assets",
            json!({"tag": "DB-1", "name": "Primary DB", "kind": "database"}),
        )
        .await;
    let ups = w
        .ok(
            &admin,
            "/api/assets",
            json!({"tag": "UPS-1", "name": "Room A UPS", "kind": "power"}),
        )
        .await;
    let (web_id, db_id, ups_id) = (
        web["id"].as_str().unwrap(),
        db["id"].as_str().unwrap(),
        ups["id"].as_str().unwrap(),
    );

    // Self-dependency and non-admin writes are refused.
    assert_eq!(
        w.post(
            &admin,
            &format!("/api/assets/{web_id}/dependencies"),
            json!({"depends_on": web_id})
        )
        .await
        .0,
        422
    );
    assert_eq!(
        w.post(
            &it,
            &format!("/api/assets/{web_id}/dependencies"),
            json!({"depends_on": db_id})
        )
        .await
        .0,
        403
    );
    assert_eq!(
        w.get(&employee, &format!("/api/assets/{web_id}/dependencies"))
            .await
            .0,
        403
    );

    w.ok(
        &admin,
        &format!("/api/assets/{web_id}/dependencies"),
        json!({"depends_on": db_id, "relation": "depends_on"}),
    )
    .await;
    w.ok(
        &admin,
        &format!("/api/assets/{db_id}/dependencies"),
        json!({"depends_on": ups_id, "relation": "powered_by"}),
    )
    .await;

    // Transitive cycle UPS-1 -> WEB-1 is refused with 422.
    assert_eq!(
        w.post(
            &admin,
            &format!("/api/assets/{ups_id}/dependencies"),
            json!({"depends_on": web_id})
        )
        .await
        .0,
        422
    );

    // DB-1 sees WEB-1 depending on it and UPS-1 as its dependency.
    let (status, deps) = w
        .get(&it, &format!("/api/assets/{db_id}/dependencies"))
        .await;
    assert_eq!(status, 200);
    assert_eq!(deps["depends_on"][0]["tag"], "UPS-1");
    assert_eq!(deps["depends_on"][0]["relation"], "powered_by");
    assert_eq!(deps["depended_on_by"][0]["tag"], "WEB-1");

    // Admin removes the dependency cleanly.
    assert_eq!(
        w.server
            .delete(&format!("/api/assets/{web_id}/dependencies/{db_id}"))
            .add_header("authorization", &admin)
            .await
            .status_code(),
        200
    );
    assert_eq!(
        w.get(&it, &format!("/api/assets/{db_id}/dependencies"))
            .await
            .1["depended_on_by"],
        json!([])
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn active_offer_routes_secondary_language_cases_to_qualified_agents_via_scim() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("delyth", "acme", &["dept=it"]);
    let requester = w.who("sian", "acme", &[]);

    assert_eq!(
        w.server
            .put("/api/languages")
            .add_header("authorization", &admin)
            .json(&json!({"primary_language": "en", "secondary_language": "cy"}))
            .await
            .status_code(),
        200
    );
    w.server
        .post("/scim/v2/Users")
        .add_header("authorization", &admin)
        .json(&json!({
            "userName": "ian",
            "displayName": "Ian English",
            "department": "it",
            "languages": ["en"],
            "location": "London"
        }))
        .await
        .assert_status(axum::http::StatusCode::CREATED);
    w.server
        .post("/scim/v2/Users")
        .add_header("authorization", &admin)
        .json(&json!({
            "userName": "delyth",
            "displayName": "Delyth Cymraeg",
            "department": "it",
            "preferredLanguage": "cy",
            "languages": ["en", "cy"],
            "location": "Cardiff",
            "manager": "ada"
        }))
        .await
        .assert_status(axum::http::StatusCode::CREATED);
    w.server
        .post("/scim/v2/Users")
        .add_header("authorization", &admin)
        .json(&json!({
            "userName": "sian",
            "displayName": "Sian Evans",
            "preferredLanguage": "cy"
        }))
        .await
        .assert_status(axum::http::StatusCode::CREATED);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-desk", "name": "IT Support", "department": "it"}),
    )
    .await;

    let made = w
        .ok(
            &requester,
            "/api/requests",
            json!({"catalogue_key": "it-desk", "subject": "Cymorth gliniadur"}),
        )
        .await;
    let detail = w
        .get(&it, &format!("/api/cases/{}", made["id"].as_str().unwrap()))
        .await
        .1;
    assert_eq!(detail["language"], "cy");
    assert_eq!(detail["assignee"], "delyth");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn audit_anchor_and_dsar_export_respect_restricted_departments() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let hr_admin = w.who("helen", "acme", &["access=admin", "dept=hr"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    assert_eq!(w.get(&it, "/api/audit/anchor").await.0, 403);
    assert_eq!(w.get(&it, "/api/compliance/dsar/bob").await.0, 403);

    let (_, anchor_before) = w.get(&admin, "/api/audit/anchor").await;
    assert!(anchor_before["entries"].as_i64().unwrap() > 0);
    let hash_before = anchor_before["tail_hash"].as_str().unwrap().to_owned();
    assert!(!hash_before.is_empty());

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-req", "name": "IT Request", "department": "it"}),
    )
    .await;
    let it_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-req", "subject": "Monitor arm"}),
        )
        .await;
    w.ok(
        &it,
        &format!("/api/cases/{}/comments", it_case["id"].as_str().unwrap()),
        json!({"body": "Internal staff note", "internal": true}),
    )
    .await;
    w.ok(
        &it,
        &format!("/api/cases/{}/comments", it_case["id"].as_str().unwrap()),
        json!({"body": "Ordered for you", "internal": false}),
    )
    .await;
    w.ok(
        &employee,
        "/api/requests",
        json!({"catalogue_key": "new-starter", "subject": "Private HR case", "form": {"name": "Bob"}}),
    )
    .await;

    // Tail anchor advances with new audit entries.
    let (_, anchor_after) = w.get(&admin, "/api/audit/anchor").await;
    assert!(
        anchor_after["last_seq"].as_i64().unwrap() > anchor_before["last_seq"].as_i64().unwrap()
    );
    assert_ne!(anchor_after["tail_hash"].as_str().unwrap(), hash_before);

    // Outside admin DSAR export includes IT case (public comments only) and omits restricted HR case.
    let (status, dsar) = w.get(&admin, "/api/compliance/dsar/bob").await;
    assert_eq!(status, 200);
    assert_eq!(dsar["cases"].as_array().unwrap().len(), 1);
    assert_eq!(dsar["cases"][0]["subject"], "Monitor arm");
    assert_eq!(
        dsar["cases"][0]["public_comments"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        dsar["cases"][0]["public_comments"][0]["body"],
        "Ordered for you"
    );
    assert_eq!(dsar["restricted_departments_omitted"], json!(["hr"]));
    assert!(dsar.get("omitted_restricted_cases").is_none());
    assert!(!dsar.to_string().contains("Internal staff note"));
    assert!(!dsar.to_string().contains("Private HR case"));

    // HR administrator DSAR export includes both cases (0 omitted).
    let (_, hr_dsar) = w.get(&hr_admin, "/api/compliance/dsar/bob").await;
    assert_eq!(hr_dsar["cases"].as_array().unwrap().len(), 2);
    assert_eq!(hr_dsar["restricted_departments_omitted"], json!([]));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn scheduled_requests_fire_recurring_and_one_off_expiry_triggers_idempotently() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "review", "name": "Quarterly review", "department": "it"}),
    )
    .await;
    assert_eq!(w.get(&it, "/api/schedules").await.0, 403);

    // One recurring 30-day schedule and one one-off licence expiry trigger, both due now.
    let recurring = w
        .ok(
            &admin,
            "/api/schedules",
            json!({
                "catalogue_key": "review",
                "subject": "Quarterly access review",
                "requester": "ada",
                "interval_days": 30,
                "next_run_at": "2020-01-01T09:00:00Z"
            }),
        )
        .await;
    let expiry = w
        .ok(
            &admin,
            "/api/schedules",
            json!({
                "catalogue_key": "review",
                "subject": "TLS certificate renewal",
                "requester": "ada",
                "next_run_at": "2020-01-01T09:00:00Z"
            }),
        )
        .await;
    assert_eq!(
        w.get(&admin, "/api/schedules")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // First run triggers both; immediate second run triggers 0.
    let first = w.ok(&admin, "/api/schedules/run", json!({})).await;
    assert_eq!(first, json!({"triggered": 2, "failed": 0}));
    let second = w.ok(&admin, "/api/schedules/run", json!({})).await;
    assert_eq!(second, json!({"triggered": 0, "failed": 0}));

    // Verify 2 cases exist, recurring stayed active with future next_run_at, expiry became inactive.
    assert_eq!(
        w.get(&it, "/api/cases").await.1.as_array().unwrap().len(),
        2
    );
    let (_, list) = w.get(&admin, "/api/schedules").await;
    let rec_row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == recurring["id"])
        .unwrap();
    let exp_row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == expiry["id"])
        .unwrap();
    assert_eq!(rec_row["active"], true);
    assert_eq!(exp_row["active"], false);

    // Delete schedule and check audit chain intact.
    assert_eq!(
        w.server
            .delete(&format!(
                "/api/schedules/{}",
                expiry["id"].as_str().unwrap()
            ))
            .add_header("authorization", &admin)
            .await
            .status_code(),
        200
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn case_presence_and_sse_detect_agent_collisions_without_leaking_restricted_cases() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it1 = w.who("ian", "acme", &["dept=it"]);
    let it2 = w.who("iris", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-help", "name": "IT help", "department": "it"}),
    )
    .await;
    let case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-help", "subject": "Wifi issue"}),
        )
        .await;
    let hr_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "Private HR", "form": {"name": "Al"}}),
        )
        .await;
    let case_id = case["id"].as_str().unwrap();
    let hr_id = hr_case["id"].as_str().unwrap();
    let path = format!("/api/cases/{case_id}/presence");

    assert_eq!(
        w.post(
            &admin,
            &format!("/api/cases/{hr_id}/presence"),
            json!({"activity": "viewing"})
        )
        .await
        .0,
        404
    );
    assert_eq!(
        w.post(&employee, &path, json!({"activity": "viewing"}))
            .await
            .0,
        403
    );

    assert_eq!(
        w.post(&it1, &path, json!({"activity": "viewing"})).await,
        (200, json!({"others": []}))
    );
    assert_eq!(
        w.post(&it2, &path, json!({"activity": "replying"})).await,
        (
            200,
            json!({"others": [{"actor": "ian", "activity": "viewing"}]})
        )
    );
    let sse = w
        .server
        .get(&format!("/api/cases/{case_id}/events?once=true"))
        .add_header("authorization", &it1)
        .await;
    assert_eq!(sse.status_code(), 200);
    let body = sse.text();
    assert!(body.contains("event: presence"));
    assert!(body.contains("\"actor\":\"iris\""));
    assert!(body.contains("\"activity\":\"replying\""));
    assert!(!body.contains("Wifi issue"));
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn signed_federation_brokers_cases_across_tenants_without_weakening_rls_or_leaking_notes() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;

    let acme_admin = w.who("ada", "acme", &["access=admin"]);
    let acme_it = w.who("ian", "acme", &["dept=it"]);
    let acme_hr = w.who("hannah", "acme", &["dept=hr"]);
    let acme_emp = w.who("bob", "acme", &[]);
    let globex_admin = w.who("gina", "globex", &["access=admin"]);
    let globex_it = w.who("greg", "globex", &["dept=it"]);

    w.ok(
        &acme_admin,
        "/api/catalogue",
        json!({"key": "it-help", "name": "IT help", "department": "it"}),
    )
    .await;
    w.ok(
        &globex_admin,
        "/api/catalogue",
        json!({"key": "shared-it", "name": "Shared IT", "department": "it"}),
    )
    .await;

    // Register matching allow-listed peers with a shared secret.
    let shared_secret = "shared-federation-secret-1234567890";
    let peer_acme = w
        .ok(
            &acme_admin,
            "/api/federation/peers",
            json!({
                "peer_key": "globex",
                "name": "Globex Shared IT",
                "remote_tenant": "globex",
                "default_catalogue_key": "it-help",
                "secret": shared_secret
            }),
        )
        .await;
    assert_eq!(peer_acme["secret"], shared_secret);
    let peers = w.get(&acme_admin, "/api/federation/peers").await.1;
    assert!(peers["items"][0].get("secret").is_none());

    w.ok(
        &globex_admin,
        "/api/federation/peers",
        json!({
            "peer_key": "acme",
            "name": "Acme Local Desk",
            "remote_tenant": "acme",
            "default_catalogue_key": "shared-it",
            "secret": shared_secret
        }),
    )
    .await;

    // Restricted HR case requires explicit confirmation to federate.
    let hr_case = w
        .ok(
            &acme_emp,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "Confidential starter", "form": {"name": "Al"}}),
        )
        .await;
    let hr_id = hr_case["id"].as_str().unwrap();
    assert_eq!(
        w.post(
            &acme_hr,
            &format!("/api/cases/{hr_id}/federate"),
            json!({"peer_key": "globex", "mode": "co_own"})
        )
        .await
        .0,
        422
    );

    // Create an IT case with both a public and an internal comment.
    let case = w
        .ok(
            &acme_emp,
            "/api/requests",
            json!({"catalogue_key": "it-help", "subject": "Core switch outage", "description": "Building A offline"}),
        )
        .await;
    let case_id = case["id"].as_str().unwrap();
    w.ok(
        &acme_it,
        &format!("/api/cases/{case_id}/comments"),
        json!({"body": "Public diagnostic info", "internal": false}),
    )
    .await;
    w.ok(
        &acme_it,
        &format!("/api/cases/{case_id}/comments"),
        json!({"body": "SECRET INTERNAL NOTE", "internal": true}),
    )
    .await;

    // Warm-transfer to globex: local case pauses in 'waiting', internal note is excluded.
    let fed = w
        .ok(
            &acme_it,
            &format!("/api/cases/{case_id}/federate"),
            json!({"peer_key": "globex", "mode": "warm_transfer"}),
        )
        .await;
    let payload_raw = fed["payload_raw"].as_str().unwrap();
    assert!(payload_raw.contains("Public diagnostic info"));
    assert!(!payload_raw.contains("SECRET INTERNAL NOTE"));
    let local_after = w.get(&acme_it, &format!("/api/cases/{case_id}")).await.1;
    assert_eq!(local_after["status"], "waiting");

    let headers = &fed["headers"];
    let ts = headers["X-ESM-Federation-Timestamp"].as_str().unwrap();
    let sig = headers["X-ESM-Federation-Signature"].as_str().unwrap();

    // Tampered signature is refused with 401.
    let bad = w
        .server
        .post("/api/federation/inbound")
        .add_header("content-type", "application/json")
        .add_header("x-esm-tenant", "globex")
        .add_header("x-esm-peer", "acme")
        .add_header("x-esm-federation-timestamp", ts)
        .add_header(
            "x-esm-federation-signature",
            "v1=0000000000000000000000000000000000000000000000000000000000000000",
        )
        .bytes(payload_raw.as_bytes().to_vec().into())
        .await;
    assert_eq!(bad.status_code(), 401);

    // Valid signed delivery creates a linked case inside globex under forced RLS.
    let delivered = w
        .server
        .post("/api/federation/inbound")
        .add_header("content-type", "application/json")
        .add_header("x-esm-tenant", "globex")
        .add_header("x-esm-peer", "acme")
        .add_header("x-esm-federation-timestamp", ts)
        .add_header("x-esm-federation-signature", sig)
        .bytes(payload_raw.as_bytes().to_vec().into())
        .await;
    assert_eq!(delivered.status_code(), 201);
    let created: Value = delivered.json();
    assert_eq!(created["action"], "created");
    let remote_case_id = created["case_id"].as_str().unwrap();

    let remote_case = w
        .get(&globex_it, &format!("/api/cases/{remote_case_id}"))
        .await
        .1;
    assert_eq!(remote_case["subject"], "Core switch outage");
    let remote_links = w
        .get(
            &globex_it,
            &format!("/api/cases/{remote_case_id}/federation"),
        )
        .await
        .1;
    assert_eq!(remote_links["items"][0]["direction"], "inbound");
    assert_eq!(remote_links["items"][0]["remote_tenant"], "acme");

    // Re-delivering the same envelope idempotently updates the existing case rather than duplicating.
    let synced = w
        .server
        .post("/api/federation/inbound")
        .add_header("content-type", "application/json")
        .add_header("x-esm-tenant", "globex")
        .add_header("x-esm-peer", "acme")
        .add_header("x-esm-federation-timestamp", ts)
        .add_header("x-esm-federation-signature", sig)
        .bytes(payload_raw.as_bytes().to_vec().into())
        .await;
    assert_eq!(synced.status_code(), 200);
    let synced_body: Value = synced.json();
    assert_eq!(synced_body["action"], "updated");
    assert_eq!(synced_body["case_id"], remote_case_id);

    // Delete peer works for admin.
    let peer_id = peer_acme["id"].as_str().unwrap();
    let del = w
        .server
        .delete(&format!("/api/federation/peers/{peer_id}"))
        .add_header("authorization", &acme_admin)
        .await;
    assert_eq!(del.status_code(), 204);

    assert_eq!(
        w.get(&acme_admin, "/api/audit/verify").await.1["intact"],
        true
    );
    assert_eq!(
        w.get(&globex_admin, "/api/audit/verify").await.1["intact"],
        true
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn guided_troubleshooting_flows_validate_acyclic_trees_and_visibility() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    // Cyclic tree is refused with 422.
    assert_eq!(
        w.post(
            &it,
            "/api/flows",
            json!({
                "key": "bad-loop",
                "title": "Loop",
                "department": "it",
                "start_node": "a",
                "nodes": [
                    {"id": "a", "prompt": "A?", "options": [{"label": "Next", "next": "b"}]},
                    {"id": "b", "prompt": "B?", "options": [{"label": "Back", "next": "a"}]}
                ]
            })
        )
        .await
        .0,
        422
    );

    // Valid published flow saved by IT staff.
    let saved = w
        .ok(
            &it,
            "/api/flows",
            json!({
                "key": "vpn-troubleshooter",
                "title": "VPN troubleshooter",
                "description": "Check common VPN issues before opening a ticket.",
                "department": "it",
                "fallback_catalogue_key": "vpn-access",
                "start_node": "start",
                "nodes": [
                    {
                        "id": "start",
                        "prompt": "Can you reach external websites?",
                        "options": [
                            {"label": "Yes", "next": "mfa"},
                            {"label": "No", "next": "wifi"}
                        ]
                    },
                    {
                        "id": "wifi",
                        "prompt": "Reconnect to Wi-Fi first",
                        "resolution": "Check your local internet connection, then reconnect VPN."
                    },
                    {
                        "id": "mfa",
                        "prompt": "Still blocked after approving MFA?",
                        "catalogue_key": "vpn-access"
                    }
                ]
            }),
        )
        .await;
    let flow_id = saved["id"].as_str().unwrap();

    // Unpublished draft is hidden from employees but visible to staff with ?all=true.
    w.ok(
        &it,
        "/api/flows",
        json!({
            "key": "draft-flow",
            "title": "Draft",
            "department": "it",
            "published": false,
            "start_node": "only",
            "nodes": [{"id": "only", "prompt": "Draft", "resolution": "WIP"}]
        }),
    )
    .await;

    let emp_flows = w.get(&employee, "/api/flows").await.1;
    assert_eq!(emp_flows["items"].as_array().unwrap().len(), 1);
    assert_eq!(emp_flows["items"][0]["key"], "vpn-troubleshooter");

    let staff_flows = w.get(&it, "/api/flows?all=true").await.1;
    assert_eq!(staff_flows["items"].as_array().unwrap().len(), 2);

    assert_eq!(
        w.server
            .delete(&format!("/api/flows/{flow_id}"))
            .add_header("authorization", &admin)
            .await
            .status_code(),
        204
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn multi_level_and_quorum_approval_policies_enforce_distinct_voters_and_veto() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let fin1 = w.who("fiona", "acme", &["dept=finance"]);
    let fin2 = w.who("felix", "acme", &["dept=finance"]);
    let fin3 = w.who("frank", "acme", &["dept=finance"]);
    let outsider = w.who("olive", "acme", &["dept=finance"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/departments",
        json!({"key": "finance", "name": "Finance", "restricted": false}),
    )
    .await;
    w.ok(
        &admin,
        "/api/workflows",
        json!({
            "key": "purchase-quorum",
            "name": "Purchase with 2-of-3 finance quorum",
            "steps": [
                {
                    "key": "mgr",
                    "title": "IT manager approval",
                    "department": "it",
                    "kind": "approval"
                },
                {
                    "key": "fin-board",
                    "title": "Finance quorum (2 of 3)",
                    "department": "finance",
                    "kind": "approval",
                    "approvers": ["fiona", "felix", "frank"],
                    "quorum": 2,
                    "depends_on": ["mgr"],
                    "when": [{"field": "amount", "op": "gt", "value": 1000}]
                },
                {
                    "key": "fulfill",
                    "title": "Order hardware",
                    "department": "it",
                    "depends_on": ["fin-board"]
                }
            ]
        }),
    )
    .await;
    w.ok(
        &admin,
        "/api/catalogue",
        json!({
            "key": "hardware-po",
            "name": "Hardware purchase",
            "department": "it",
            "workflow_key": "purchase-quorum",
            "form": [{"key": "amount", "label": "Amount", "kind": "number", "required": true}]
        }),
    )
    .await;

    let case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "hardware-po", "subject": "Server rack", "form": {"amount": 5000}}),
        )
        .await;
    let id = case["id"].as_str().unwrap();

    // Level 1: IT manager approves, releasing the 2-of-3 finance quorum step.
    w.ok(
        &it,
        &format!("/api/cases/{id}/tasks/mgr"),
        json!({"decision": "approve"}),
    )
    .await;

    // Finance department member not in the approvers pool is refused (403).
    assert_eq!(
        w.post(
            &outsider,
            &format!("/api/cases/{id}/tasks/fin-board"),
            json!({"decision": "approve"})
        )
        .await
        .0,
        403
    );

    // First quorum vote records 1/2 and keeps task ready and fulfill pending.
    let first_vote = w
        .ok(
            &fin1,
            &format!("/api/cases/{id}/tasks/fin-board"),
            json!({"decision": "approve", "note": "Budget verified"}),
        )
        .await;
    assert_eq!(first_vote["status"], "pending_quorum");
    assert_eq!(first_vote["votes"], 1);
    assert_eq!(first_vote["quorum"], 2);

    // Same approver cannot vote twice (422).
    assert_eq!(
        w.post(
            &fin1,
            &format!("/api/cases/{id}/tasks/fin-board"),
            json!({"decision": "approve"})
        )
        .await
        .0,
        422
    );

    let mid = w.get(&it, &format!("/api/cases/{id}")).await.1;
    let fin_task = mid["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["key"] == "fin-board")
        .unwrap();
    assert_eq!(fin_task["state"], "ready");
    assert_eq!(fin_task["approvals_count"], 1);

    // Second distinct approver satisfies quorum and releases 'fulfill'.
    w.ok(
        &fin2,
        &format!("/api/cases/{id}/tasks/fin-board"),
        json!({"decision": "approve"}),
    )
    .await;
    let after = w.get(&it, &format!("/api/cases/{id}")).await.1;
    let fulfill = after["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["key"] == "fulfill")
        .unwrap();
    assert_eq!(fulfill["state"], "ready");

    // Veto test: one rejection on a quorum step immediately rejects the case.
    let case2 = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "hardware-po", "subject": "Unbudgeted rack", "form": {"amount": 9000}}),
        )
        .await;
    let id2 = case2["id"].as_str().unwrap();
    w.ok(
        &it,
        &format!("/api/cases/{id2}/tasks/mgr"),
        json!({"decision": "approve"}),
    )
    .await;
    w.ok(
        &fin3,
        &format!("/api/cases/{id2}/tasks/fin-board"),
        json!({"decision": "reject", "note": "Over budget"}),
    )
    .await;
    let rejected = w.get(&it, &format!("/api/cases/{id2}")).await.1;
    assert_eq!(rejected["status"], "rejected");

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn chat_handoff_creates_case_from_transcript_with_idempotency() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let employee = w.who("bob", "acme", &[]);
    let it = w.who("ian", "acme", &["dept=it"]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-help", "name": "IT help", "department": "it"}),
    )
    .await;

    // Empty transcript is rejected with 422.
    assert_eq!(
        w.post(
            &employee,
            "/api/channels/chat/handoff",
            json!({"catalogue_key": "it-help", "subject": "Empty", "messages": []})
        )
        .await
        .0,
        422
    );

    let payload = json!({
        "catalogue_key": "it-help",
        "subject": "Printer jam on 3rd floor",
        "messages": [
            {"sender": "user", "text": "The 3rd floor printer is jammed."},
            {"sender": "assistant", "text": "Did you try opening tray 2?"},
            {"sender": "user", "text": "Yes, paper is still stuck inside the fuser."}
        ]
    });
    let first = w
        .server
        .post("/api/channels/chat/handoff")
        .add_header("authorization", &employee)
        .add_header("idempotency-key", "chat-handoff-key-1")
        .json(&payload)
        .await;
    assert_eq!(first.status_code(), 200);
    let created: Value = first.json();
    let id = created["id"].as_str().unwrap();

    // Idempotent retry returns the same case.
    let second = w
        .server
        .post("/api/channels/chat/handoff")
        .add_header("authorization", &employee)
        .add_header("idempotency-key", "chat-handoff-key-1")
        .json(&payload)
        .await;
    assert_eq!(second.status_code(), 200);
    assert_eq!(second.json::<Value>()["id"], id);

    let detail = w.get(&it, &format!("/api/cases/{id}")).await.1;
    assert_eq!(detail["channel"], "chat");
    assert!(
        detail["description"]
            .as_str()
            .unwrap()
            .contains("[user] Yes, paper is still stuck inside the fuser.")
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn fallback_default_sla_applies_without_dept_policy_and_low_csat_queues_ids_only_webhook() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    // Configure tenant fallback default SLA for normal priority (no IT department SLA set).
    assert_eq!(
        w.server
            .put("/api/sla-policies/defaults")
            .add_header("authorization", &admin)
            .json(&json!({
                "priority": "normal",
                "response_minutes": 60,
                "resolve_minutes": 240
            }))
            .await
            .status_code(),
        200
    );
    let defaults = w.get(&admin, "/api/sla-policies/defaults").await.1;
    assert_eq!(defaults.as_array().unwrap().len(), 1);
    assert_eq!(defaults[0]["resolve_minutes"], 240);

    // Register a webhook subscribed to low CSAT alerts.
    w.ok(
        &admin,
        "/api/webhooks",
        json!({"url": "https://hooks.example.org/csat", "events": ["case.satisfaction.low"]}),
    )
    .await;
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-help", "name": "IT help", "department": "it"}),
    )
    .await;

    // Opening a case in IT with no department SLA gets targets from default_sla_policies.
    let created = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-help", "subject": "Monitor flicker"}),
        )
        .await;
    let id = created["id"].as_str().unwrap();
    let detail = w.get(&it, &format!("/api/cases/{id}")).await.1;
    assert!(detail["response_due"].is_string());
    assert!(detail["resolve_due"].is_string());

    // Resolve and submit a low rating (2); verify ids-only outbox event is queued (no rating value).
    assert_eq!(
        w.server
            .patch(&format!("/api/cases/{id}"))
            .add_header("authorization", &it)
            .json(&json!({"status": "resolved"}))
            .await
            .status_code(),
        200
    );
    w.ok(
        &employee,
        &format!("/api/cases/{id}/satisfaction"),
        json!({"rating": 2}),
    )
    .await;

    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    let outbox: Vec<(String, Value)> =
        sqlx::query_as("SELECT kind, payload FROM outbox WHERE kind = 'case.satisfaction.low'")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    drop(tx);
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].1["case_id"], id);
    assert!(outbox[0].1.get("rating").is_none());

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn local_triage_suggests_similar_visible_cases_without_leaking_restricted_cases_or_internal_notes()
 {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);
    let other_emp = w.who("eve", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "vpn-support", "name": "VPN connectivity support", "department": "it", "kind": "incident"}),
    )
    .await;

    // Open and resolve an IT case with a public fix and an internal note.
    let it_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "vpn-support", "subject": "VPN tunnel drops after MFA"}),
        )
        .await;
    let it_id = it_case["id"].as_str().unwrap();
    w.ok(
        &it,
        &format!("/api/cases/{it_id}/comments"),
        json!({"body": "Re-register authenticator token in portal", "internal": false}),
    )
    .await;
    w.ok(
        &it,
        &format!("/api/cases/{it_id}/comments"),
        json!({"body": "SECRET INTERNAL DIAGNOSTIC", "internal": true}),
    )
    .await;

    // Open a restricted HR case with overlapping keywords.
    w.ok(
        &employee,
        "/api/requests",
        json!({"catalogue_key": "new-starter", "subject": "Confidential VPN tunnel grievance", "form": {"name": "Al"}}),
    )
    .await;

    // IT agent sees the similar IT case (and public fix, never internal note) and NEVER sees the restricted HR case.
    let res = w
        .ok(
            &it,
            "/api/cases/triage",
            json!({"subject": "VPN tunnel disconnects on MFA login"}),
        )
        .await;
    assert_eq!(res["suggested_catalogue"]["key"], "vpn-support");
    let similar = res["similar_cases"].as_array().unwrap();
    assert_eq!(similar.len(), 1);
    assert_eq!(similar[0]["id"], it_id);
    assert_eq!(
        similar[0]["latest_public_note"],
        "Re-register authenticator token in portal"
    );
    assert!(!res.to_string().contains("SECRET INTERNAL DIAGNOSTIC"));
    assert!(
        !res.to_string()
            .contains("Confidential VPN tunnel grievance")
    );

    // Another employee cannot see bob's IT case or HR case.
    let other_res = w
        .ok(
            &other_emp,
            "/api/cases/triage",
            json!({"subject": "VPN tunnel disconnects"}),
        )
        .await;
    assert_eq!(other_res["similar_cases"].as_array().unwrap().len(), 0);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn reusable_agent_runbooks_attach_checklist_steps_and_approvals_to_cases() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "db-change", "name": "Database change", "department": "it", "kind": "change"}),
    )
    .await;

    let saved = w
        .ok(
            &it,
            "/api/runbooks",
            json!({
                "key": "db-failover",
                "title": "PostgreSQL failover checklist",
                "department": "it",
                "steps": [
                    {"key": "approve", "title": "Peer review failover plan", "department": "it", "kind": "approval"},
                    {"key": "snapshot", "title": "Take WAL snapshot", "department": "it", "depends_on": ["approve"], "due_hours": 2}
                ]
            }),
        )
        .await;
    let rb_id = saved["id"].as_str().unwrap();
    assert_eq!(
        w.get(&it, "/api/runbooks").await.1["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "db-change", "subject": "Primary failover drill"}),
        )
        .await;
    let case_id = case["id"].as_str().unwrap();

    // Non-agent cannot apply runbook.
    assert_eq!(
        w.server
            .post(&format!("/api/cases/{case_id}/runbooks/db-failover/apply"))
            .add_header("authorization", &employee)
            .await
            .status_code(),
        403
    );

    // Owning agent applies runbook: appends prefixed tasks with dependencies intact.
    let applied = w
        .server
        .post(&format!("/api/cases/{case_id}/runbooks/db-failover/apply"))
        .add_header("authorization", &it)
        .await;
    assert_eq!(applied.status_code(), 200);
    assert_eq!(applied.json::<Value>()["steps_added"], 2);

    // Re-applying the same runbook returns 422.
    assert_eq!(
        w.server
            .post(&format!("/api/cases/{case_id}/runbooks/db-failover/apply"))
            .add_header("authorization", &it)
            .await
            .status_code(),
        422
    );

    let detail = w.get(&it, &format!("/api/cases/{case_id}")).await.1;
    let tasks = detail["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0]["key"], "rb:db-failover:approve");
    assert_eq!(tasks[0]["state"], "ready");
    assert_eq!(tasks[1]["key"], "rb:db-failover:snapshot");
    assert_eq!(tasks[1]["state"], "pending");

    assert_eq!(
        w.server
            .delete(&format!("/api/runbooks/{rb_id}"))
            .add_header("authorization", &admin)
            .await
            .status_code(),
        204
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn asset_maintenance_mode_register_filters_and_idempotent_sync() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let svc = w.who("intune-sync", "acme", &["svc=true"]);
    let staff = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    // Non-admin/non-service caller is refused on /api/assets/sync.
    assert_eq!(
        w.post(
            &staff,
            "/api/assets/sync",
            json!({
                "source": "intune",
                "assets": [{"tag": "MDM-1", "name": "MacBook Pro", "kind": "laptop"}]
            }),
        )
        .await
        .0,
        403
    );
    assert_eq!(w.get(&employee, "/api/assets").await.0, 403);

    // Sync creates two assets via machine service account.
    let first = w
        .ok(
            &svc,
            "/api/assets/sync",
            json!({
                "source": "intune",
                "assets": [
                    {
                        "tag": "MDM-1",
                        "name": "MacBook Pro 14",
                        "kind": "laptop",
                        "site": "Cardiff",
                        "maintenance_mode": false
                    },
                    {
                        "tag": "SRV-9",
                        "name": "Core Switch",
                        "kind": "network",
                        "site": "Swansea",
                        "maintenance_mode": true
                    }
                ]
            }),
        )
        .await;
    assert_eq!(first["created"], 2);
    assert_eq!(first["updated"], 0);

    let before = w
        .get(&staff, "/api/assets?kind=laptop&site=cardiff")
        .await
        .1;
    assert_eq!(before.as_array().unwrap().len(), 1);
    let mdm_id = before[0]["id"].as_str().unwrap().to_string();

    // Filter by maintenance=true returns only SRV-9.
    let in_maint = w.get(&staff, "/api/assets?maintenance=true").await.1;
    assert_eq!(in_maint.as_array().unwrap().len(), 1);
    assert_eq!(in_maint[0]["tag"], "SRV-9");

    // Re-sync updates MDM-1 in place (preserving UUID) and flips maintenance_mode on.
    let second = w
        .ok(
            &svc,
            "/api/assets/sync",
            json!({
                "source": "intune",
                "assets": [
                    {
                        "tag": "MDM-1",
                        "name": "MacBook Pro 14 (M4)",
                        "kind": "laptop",
                        "site": "Cardiff",
                        "maintenance_mode": true
                    }
                ]
            }),
        )
        .await;
    assert_eq!(second["created"], 0);
    assert_eq!(second["updated"], 1);

    let after = w.get(&staff, "/api/assets?maintenance=true").await.1;
    assert_eq!(after.as_array().unwrap().len(), 2);
    let mdm_after = after
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["tag"] == "MDM-1")
        .unwrap();
    assert_eq!(mdm_after["id"].as_str().unwrap(), mdm_id);
    assert_eq!(mdm_after["name"], "MacBook Pro 14 (M4)");

    // Admin PUT preserves maintenance_mode when omitted, and can clear it explicitly.
    assert_eq!(
        w.server
            .put(&format!("/api/assets/{mdm_id}"))
            .add_header("authorization", &admin)
            .json(&json!({
                "tag": "MDM-1",
                "name": "MacBook Pro 14 (M4)",
                "kind": "laptop",
                "owner": null,
                "site": "Cardiff"
            }))
            .await
            .status_code(),
        200
    );
    assert_eq!(
        w.get(&staff, "/api/assets?maintenance=true")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        2
    );

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn external_connectors_queue_signed_idempotent_runs_and_protect_restricted_cases() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "hr-hire", "name": "New Hire", "department": "hr", "kind": "request"}),
    )
    .await;
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-acc", "name": "Account", "department": "it", "kind": "request"}),
    )
    .await;

    let (status, created) = w
        .post(
            &admin,
            "/api/connectors",
            json!({
                "key": "workday-hris",
                "name": "Workday HRIS",
                "system_kind": "hris",
                "endpoint_url": "https://hris.example.org/hooks/esm",
                "allowed_departments": ["hr"]
            }),
        )
        .await;
    assert_eq!(status, 201);
    let conn_id = created["id"].as_str().unwrap();
    assert!(created["secret"].as_str().unwrap().len() >= 32);

    // Listing connectors never exposes the secret.
    let listed = w.get(&admin, "/api/connectors").await.1;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    assert!(listed["items"][0].get("secret").is_none());

    let hr_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "hr-hire", "subject": "Hire Alex"}),
        )
        .await;
    let hr_id = hr_case["id"].as_str().unwrap();
    let it_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-acc", "subject": "Create SSO"}),
        )
        .await;
    let it_id = it_case["id"].as_str().unwrap();

    // IT cannot trigger an HR-only connector (403).
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{it_id}/connectors/workday-hris/run"),
            json!({"action": "provision_worker", "idempotency_key": "key-it-1"}),
        )
        .await
        .0,
        403
    );

    // Admin outside restricted HR sees 404.
    assert_eq!(
        w.post(
            &admin,
            &format!("/api/cases/{hr_id}/connectors/workday-hris/run"),
            json!({
                "action": "provision_worker",
                "idempotency_key": "key-admin-1",
                "confirm_restricted": true
            }),
        )
        .await
        .0,
        404
    );

    // Restricted HR case requires confirm_restricted: true.
    assert_eq!(
        w.post(
            &hr,
            &format!("/api/cases/{hr_id}/connectors/workday-hris/run"),
            json!({"action": "provision_worker", "idempotency_key": "key-hr-1"}),
        )
        .await
        .0,
        422
    );

    // Valid run queues a signed envelope and replays idempotently on retry.
    let first = w
        .ok(
            &hr,
            &format!("/api/cases/{hr_id}/connectors/workday-hris/run"),
            json!({
                "action": "provision_worker",
                "idempotency_key": "key-hr-1",
                "payload": {"cost_centre": "CC-42", "note": "sensitive-payroll-secret"},
                "confirm_restricted": true
            }),
        )
        .await;
    assert_eq!(first["replayed"], false);
    assert!(first["signature"].as_str().unwrap().starts_with("v1="));

    let replay = w
        .ok(
            &hr,
            &format!("/api/cases/{hr_id}/connectors/workday-hris/run"),
            json!({
                "action": "provision_worker",
                "idempotency_key": "key-hr-1",
                "confirm_restricted": true
            }),
        )
        .await;
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["id"], first["id"]);

    // Conflicting action on the same idempotency_key returns 409.
    assert_eq!(
        w.post(
            &hr,
            &format!("/api/cases/{hr_id}/connectors/workday-hris/run"),
            json!({
                "action": "terminate_worker",
                "idempotency_key": "key-hr-1",
                "confirm_restricted": true
            }),
        )
        .await
        .0,
        409
    );

    let runs = w
        .get(&hr, &format!("/api/cases/{hr_id}/connectors/runs"))
        .await
        .1;
    assert_eq!(runs["items"].as_array().unwrap().len(), 1);

    // Audit never leaks payload content.
    let log = w.get(&admin, "/api/audit").await.1;
    assert!(!log.to_string().contains("sensitive-payroll-secret"));

    assert_eq!(
        w.server
            .delete(&format!("/api/connectors/{conn_id}"))
            .add_header("authorization", &admin)
            .await
            .status_code(),
        204
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn mcp_endpoint_enforces_caller_rls_restricted_visibility_and_audited_tools() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-vpn", "name": "VPN Access", "department": "it", "kind": "incident"}),
    )
    .await;
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "hr-grievance", "name": "HR Grievance", "department": "hr", "kind": "request"}),
    )
    .await;

    // 1. initialize & tools/list
    let init = w
        .ok(
            &it,
            "/api/mcp",
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}),
        )
        .await;
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");

    let tools = w
        .ok(
            &it,
            "/api/mcp",
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        )
        .await;
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"get_blueprint"));
    assert!(names.contains(&"get_case"));
    assert!(names.contains(&"create_case"));

    // 2. get_blueprint returns caller-scoped tenant catalogue & departments.
    let bp = w
        .ok(
            &it,
            "/api/mcp",
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {"name": "get_blueprint", "arguments": {}}
            }),
        )
        .await;
    assert_eq!(bp["result"]["isError"], false);
    assert_eq!(bp["result"]["structuredContent"]["tenant"], "acme");
    assert_eq!(
        bp["result"]["structuredContent"]["catalogue"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    // 3. Employee creates a restricted HR case and an IT incident via MCP create_case.
    let hr_res = w
        .ok(
            &employee,
            "/api/mcp",
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "create_case",
                    "arguments": {
                        "catalogue_key": "hr-grievance",
                        "subject": "Confidential HR matter"
                    }
                }
            }),
        )
        .await;
    assert_eq!(hr_res["result"]["isError"], false);
    let hr_case_id = hr_res["result"]["structuredContent"]["id"]
        .as_str()
        .unwrap();

    let it_res = w
        .ok(
            &employee,
            "/api/mcp",
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "create_case",
                    "arguments": {
                        "catalogue_key": "it-vpn",
                        "subject": "VPN tunnel drops every hour"
                    }
                }
            }),
        )
        .await;
    assert_eq!(it_res["result"]["isError"], false);
    let it_case_id = it_res["result"]["structuredContent"]["id"]
        .as_str()
        .unwrap();

    // 4. Admin outside restricted HR cannot read the HR case via MCP get_case (returns not found).
    let denied = w
        .ok(
            &admin,
            "/api/mcp",
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {"name": "get_case", "arguments": {"id": hr_case_id}}
            }),
        )
        .await;
    assert_eq!(denied["result"]["isError"], true);
    assert!(!denied.to_string().contains("Confidential HR matter"));

    // 5. HR agent CAN read the restricted HR case, and the read is audited.
    let allowed = w
        .ok(
            &hr,
            "/api/mcp",
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {"name": "get_case", "arguments": {"id": hr_case_id}}
            }),
        )
        .await;
    assert_eq!(allowed["result"]["isError"], false);
    assert_eq!(
        allowed["result"]["structuredContent"]["subject"],
        "Confidential HR matter"
    );

    // 6. IT agent gets triage suggestions for VPN without seeing restricted HR cases.
    let triage = w
        .ok(
            &it,
            "/api/mcp",
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "suggest_triage",
                    "arguments": {"subject": "VPN tunnel drops"}
                }
            }),
        )
        .await;
    assert_eq!(triage["result"]["isError"], false);
    assert_eq!(
        triage["result"]["structuredContent"]["similar_cases"][0]["id"],
        it_case_id
    );
    assert!(!triage.to_string().contains("Confidential HR matter"));

    let log = w.get(&hr_member(&w), "/api/audit").await.1;
    assert!(log.as_array().unwrap().iter().any(|e| {
        e["action"] == "case.read_restricted"
            && e["subject"] == hr_case_id
            && e["detail"]["via"] == "mcp"
    }));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn admin_ip_allowlist_restricts_scim_and_audit_only() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let verifier = w.keys.verifier("authentication-service", "main-x-service");
    let allowlist =
        enterprise_service_management::ip_allowlist::AllowList::parse("10.20.0.0/16").unwrap();
    // The requests come through a proxy named in TRUSTED_PROXIES; only then does
    // X-Forwarded-For say who the client is.
    let proxy = std::net::SocketAddr::from(([192, 0, 2, 1], 4000));
    let defaults = Defaults {
        database: "esm",
        ..Defaults::default()
    };
    let config = Config::from_lookup(&Environment::Test, &defaults, |name| {
        (name == "TRUSTED_PROXIES").then(|| "192.0.2.1".to_owned())
    })
    .unwrap();
    let ctx = AppContext::new(Environment::Test, w.database.pool.clone(), config);
    let guarded = TestServer::new(
        app::router(&ctx, Auth::from(verifier).with_ip_allowlist(allowlist))
            .unwrap()
            .layer(axum::Extension(axum::extract::ConnectInfo(proxy))),
    );

    // Blocked IP cannot access /api/audit or /scim/v2/Users.
    assert_eq!(
        guarded
            .get("/api/audit")
            .add_header("authorization", &admin)
            .add_header("x-forwarded-for", "203.0.113.5")
            .await
            .status_code(),
        403
    );
    assert_eq!(
        guarded
            .get("/scim/v2/Users")
            .add_header("authorization", &admin)
            .add_header("x-forwarded-for", "203.0.113.5")
            .await
            .status_code(),
        403
    );

    // Allowed CIDR can access /api/audit and /scim/v2/Users.
    assert_eq!(
        guarded
            .get("/api/audit")
            .add_header("authorization", &admin)
            .add_header("x-forwarded-for", "10.20.4.9")
            .await
            .status_code(),
        200
    );
    assert_eq!(
        guarded
            .get("/scim/v2/Users")
            .add_header("authorization", &admin)
            .add_header("x-forwarded-for", "10.20.4.9")
            .await
            .status_code(),
        200
    );

    // Regular portal/agent endpoints remain accessible from any IP.
    assert_eq!(
        guarded
            .get("/api/me")
            .add_header("authorization", &admin)
            .add_header("x-forwarded-for", "203.0.113.5")
            .await
            .status_code(),
        200
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn email_thank_you_keeps_resolved_case_closed_while_followup_reopens() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let gateway = w.who("mail", "acme", &["svc=true"]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-help", "name": "IT Help", "department": "it", "kind": "incident"}),
    )
    .await;
    w.ok(
        &admin,
        "/scim/v2/Users",
        json!({"userName": "bob", "emails": [{"value": "bob@example.org"}]}),
    )
    .await;

    let send = async |id: &str, extra: &str, body: &str| {
        let raw = format!(
            "Message-ID: <{id}@example.org>\r\nFrom: bob@example.org\r\nSubject: Printer\r\n{extra}\r\n{body}"
        );
        answer(
            &w.server
                .post("/api/channels/email/raw?catalogue_key=it-help")
                .add_header("authorization", &gateway)
                .add_header("x-esm-sender", "bob@example.org")
                .bytes(raw.into())
                .content_type("message/rfc822")
                .await,
        )
    };

    let (status, made) = send("m1", "", "Printer offline").await;
    assert_eq!(status, 200);
    let case_id = made["id"].as_str().unwrap();
    let case_path = format!("/api/cases/{case_id}");

    // Agent resolves the case.
    assert_eq!(
        w.server
            .patch(&case_path)
            .add_header("authorization", &it)
            .json(&json!({"status": "resolved", "resolution_note": "Replaced toner."}))
            .await
            .status_code(),
        200
    );

    // Brief Welsh/English thank-you appends a comment without reopening the resolved case.
    let (status, _) = send(
        "m2",
        "In-Reply-To: <m1@example.org>\r\n",
        "Diolch yn fawr! All sorted.\r\n\r\n> Replaced toner.",
    )
    .await;
    assert_eq!(status, 200);
    let after_thanks = w.get(&it, &case_path).await.1;
    assert_eq!(after_thanks["status"], "resolved");
    assert!(!after_thanks["resolved_at"].is_null());

    // A substantive follow-up reopens the resolved case to in_progress.
    let (status, _) = send(
        "m3",
        "In-Reply-To: <m1@example.org>\r\n",
        "Thanks, but it is still jamming when printing double-sided.",
    )
    .await;
    assert_eq!(status, 200);
    let after_followup = w.get(&it, &case_path).await.1;
    assert_eq!(after_followup["status"], "in_progress");
    assert!(after_followup["resolved_at"].is_null());

    let log = w.get(&admin, "/api/audit").await.1;
    assert!(log.as_array().unwrap().iter().any(|e| {
        e["action"] == "case.commented"
            && e["subject"] == case_id
            && e["detail"]["thank_you"] == true
    }));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn internal_mentions_notify_owning_colleagues_without_leaking_restricted_cases() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let hana = w.who("hana", "acme", &["dept=hr"]);
    let helen = w.who("helen", "acme", &["dept=hr"]);
    let ian = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "hr-case", "name": "HR Case", "department": "hr", "kind": "request"}),
    )
    .await;
    let created = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "hr-case", "subject": "Confidential review"}),
        )
        .await;
    let case_id = created["id"].as_str().unwrap();

    // HR agent writes an internal note mentioning HR colleague @helen, IT agent @ian, self @hana, and an email.
    w.ok(
        &hana,
        &format!("/api/cases/{case_id}/comments"),
        json!({
            "body": "Looping in @helen, @ian, @hana and foo@example.org for context.",
            "internal": true
        }),
    )
    .await;

    // Owning HR colleague receives case.mentioned in their inbox.
    let helen_inbox = w.get(&helen, "/api/notifications").await.1;
    assert!(
        helen_inbox
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "case.mentioned" && n["case_id"] == case_id)
    );

    // Non-HR agent @ian receives ZERO notifications for the restricted HR case.
    let ian_inbox = w.get(&ian, "/api/notifications").await.1;
    assert!(
        !ian_inbox
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["case_id"] == case_id)
    );

    // Author @hana does not receive a self-mention notification.
    let hana_inbox = w.get(&hana, "/api/notifications").await.1;
    assert!(
        !hana_inbox
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "case.mentioned")
    );

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn draft_article_captures_unpublished_kb_from_public_resolution_only() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-fix", "name": "IT Fix", "department": "it", "kind": "incident"}),
    )
    .await;
    let case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-fix", "subject": "Fix Wi-Fi certificate"}),
        )
        .await;
    let case_id = case["id"].as_str().unwrap();

    // Unresolved case refuses drafting (422).
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{case_id}/draft-article"),
            json!({})
        )
        .await
        .0,
        422
    );

    // Add a public resolution note and a later internal note.
    assert_eq!(
        w.server
            .patch(&format!("/api/cases/{case_id}"))
            .add_header("authorization", &it)
            .json(&json!({
                "status": "resolved",
                "resolution_note": "Renew the WPA2 enterprise certificate in System Settings."
            }))
            .await
            .status_code(),
        200
    );
    w.ok(
        &it,
        &format!("/api/cases/{case_id}/comments"),
        json!({"body": "SECRET-INTERNAL-DIAGNOSTIC-ONLY", "internal": true}),
    )
    .await;

    // Employee cannot draft KB articles (403).
    assert_eq!(
        w.post(
            &employee,
            &format!("/api/cases/{case_id}/draft-article"),
            json!({})
        )
        .await
        .0,
        403
    );

    // Owning agent creates an unpublished draft from the public resolution note (never internal note!).
    let draft = w
        .ok(
            &it,
            &format!("/api/cases/{case_id}/draft-article"),
            json!({}),
        )
        .await;
    assert_eq!(draft["published"], false);
    assert_eq!(draft["department"], "it");
    assert_eq!(draft["title"], "Fix Wi-Fi certificate");

    // Draft is hidden from public /api/knowledge until published, and visible to IT under ?all=true.
    assert_eq!(w.get(&employee, "/api/knowledge").await.1, json!([]));
    let all = w.get(&it, "/api/knowledge?all=true").await.1;
    assert_eq!(all.as_array().unwrap().len(), 1);
    assert_eq!(
        all[0]["body"],
        "Renew the WPA2 enterprise certificate in System Settings."
    );
    assert!(!all.to_string().contains("SECRET-INTERNAL-DIAGNOSTIC-ONLY"));

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn known_error_workarounds_surface_on_linked_incidents_and_problem_broadcast_resolves() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-prob", "name": "IT Problem", "department": "it", "kind": "problem"}),
    )
    .await;
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-inc", "name": "IT Incident", "department": "it", "kind": "incident"}),
    )
    .await;

    let prob = w
        .ok(
            &it,
            "/api/requests",
            json!({"catalogue_key": "it-prob", "subject": "SSO token clock skew"}),
        )
        .await;
    let prob_id = prob["id"].as_str().unwrap();
    let inc = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-inc", "subject": "Cannot sign in to payroll"}),
        )
        .await;
    let inc_id = inc["id"].as_str().unwrap();

    // Non-problem case refuses workaround (422).
    assert_eq!(
        w.server
            .put(&format!("/api/cases/{inc_id}/workaround"))
            .add_header("authorization", &it)
            .json(&json!({"known_error": true, "workaround": "Restart browser"}))
            .await
            .status_code(),
        422
    );

    // Record Known Error workaround on the problem case and link incident -> problem.
    assert_eq!(
        w.server
            .put(&format!("/api/cases/{prob_id}/workaround"))
            .add_header("authorization", &it)
            .json(&json!({
                "known_error": true,
                "workaround": "Sync NTP clock and re-authenticate."
            }))
            .await
            .status_code(),
        200
    );
    w.ok(
        &it,
        &format!("/api/cases/{inc_id}/links"),
        json!({"to": prob_id, "relation": "caused_by"}),
    )
    .await;

    // Viewing the linked incident surfaces the Known Error workaround automatically.
    let detail = w.get(&it, &format!("/api/cases/{inc_id}")).await.1;
    assert_eq!(detail["linked_known_errors"].as_array().unwrap().len(), 1);
    assert_eq!(
        detail["linked_known_errors"][0]["workaround"],
        "Sync NTP clock and re-authenticate."
    );

    // Broadcasting from the problem case with resolve_children resolves linked own-department incidents.
    let b = w
        .ok(
            &it,
            &format!("/api/cases/{prob_id}/broadcast"),
            json!({"body": "Permanent NTP fix deployed.", "resolve_children": true}),
        )
        .await;
    assert_eq!(b["children_updated"], 1);
    assert_eq!(b["children_resolved"], 1);
    assert_eq!(
        w.get(&it, &format!("/api/cases/{inc_id}")).await.1["status"],
        "resolved"
    );

    // Audit never stores workaround body text.
    let log = w.get(&admin, "/api/audit").await.1;
    assert!(!log.to_string().contains("Sync NTP clock"));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn change_calendar_detects_freeze_blackouts_and_concurrent_asset_conflicts() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-chg", "name": "IT Change", "department": "it", "kind": "change"}),
    )
    .await;
    w.ok(
        &admin,
        "/api/assets",
        json!({"tag": "DB-CORE-1", "name": "Core Postgres", "kind": "database"}),
    )
    .await;

    let (status, freeze) = w
        .post(
            &admin,
            "/api/change-freezes",
            json!({
                "name": "Year-end financial freeze",
                "starts_at": "2027-06-10T00:00:00Z",
                "ends_at": "2027-06-15T23:59:59Z",
                "reason": "Statutory accounting close"
            }),
        )
        .await;
    assert_eq!(status, 201);
    let freeze_id = freeze["id"].as_str().unwrap();

    let c1 = w
        .ok(
            &it,
            "/api/requests",
            json!({"catalogue_key": "it-chg", "subject": "Upgrade DB minor version"}),
        )
        .await;
    let c2 = w
        .ok(
            &it,
            "/api/requests",
            json!({"catalogue_key": "it-chg", "subject": "Rotate DB TLS cert"}),
        )
        .await;
    let c1_id = c1["id"].as_str().unwrap();
    let c2_id = c2["id"].as_str().unwrap();

    for cid in [c1_id, c2_id] {
        w.ok(
            &it,
            &format!("/api/cases/{cid}/assets"),
            json!({"tag": "DB-CORE-1"}),
        )
        .await;
    }

    // Schedule change 1 inside the freeze window -> reports freeze conflict.
    let s1 = w
        .server
        .put(&format!("/api/cases/{c1_id}/schedule"))
        .add_header("authorization", &it)
        .json(&json!({
            "change_type": "normal",
            "planned_start": "2027-06-11T02:00:00Z",
            "planned_end": "2027-06-11T04:00:00Z"
        }))
        .await;
    assert_eq!(s1.status_code(), 200);
    let s1_json: Value = s1.json();
    assert_eq!(s1_json["conflicts"]["freezes"].as_array().unwrap().len(), 1);
    assert_eq!(
        s1_json["conflicts"]["asset_overlaps"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // Schedule change 2 overlapping change 1 on the same DB-CORE-1 asset -> detects both freeze and asset clash.
    let s2 = w
        .server
        .put(&format!("/api/cases/{c2_id}/schedule"))
        .add_header("authorization", &it)
        .json(&json!({
            "change_type": "emergency",
            "planned_start": "2027-06-11T03:00:00Z",
            "planned_end": "2027-06-11T05:00:00Z"
        }))
        .await;
    assert_eq!(s2.status_code(), 200);
    let s2_json: Value = s2.json();
    assert_eq!(s2_json["conflicts"]["freezes"].as_array().unwrap().len(), 1);
    assert_eq!(
        s2_json["conflicts"]["asset_overlaps"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        s2_json["conflicts"]["asset_overlaps"][0]["asset_tag"],
        "DB-CORE-1"
    );

    let cal = w
        .get(
            &it,
            "/api/changes/calendar?from=2027-06-01T00:00:00Z&to=2027-06-30T23:59:59Z",
        )
        .await
        .1;
    assert_eq!(cal["changes"].as_array().unwrap().len(), 2);
    assert_eq!(cal["freezes"].as_array().unwrap().len(), 1);

    assert_eq!(
        w.server
            .delete(&format!("/api/change-freezes/{freeze_id}"))
            .add_header("authorization", &admin)
            .await
            .status_code(),
        204
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn status_notices_publish_portal_advisories_under_tenant_rls() {
    let w = world().await;
    w.set_up("acme").await;
    w.set_up("globex").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);
    let other_emp = w.who("gus", "globex", &[]);

    // Employees cannot publish advisories (403).
    assert_eq!(
        w.post(
            &employee,
            "/api/status-notices",
            json!({"title": "Outage", "body": "Down", "severity": "outage"}),
        )
        .await
        .0,
        403
    );

    // Staff publishes an outage notice.
    let (status, created) = w
        .post(
            &it,
            "/api/status-notices",
            json!({
                "title": "VPN gateway maintenance",
                "body": "Brief reconnect expected between 22:00 and 22:15 UTC.",
                "severity": "maintenance"
            }),
        )
        .await;
    assert_eq!(status, 201);
    let id = created["id"].as_str().unwrap();

    // Employees in acme see it; employees in globex do not.
    let acme_list = w.get(&employee, "/api/status-notices").await.1;
    assert_eq!(acme_list["items"].as_array().unwrap().len(), 1);
    assert_eq!(acme_list["items"][0]["title"], "VPN gateway maintenance");
    assert_eq!(
        w.get(&other_emp, "/api/status-notices").await.1["items"],
        json!([])
    );

    // Admin deletes the advisory; audit never leaks body text.
    assert_eq!(
        w.server
            .delete(&format!("/api/status-notices/{id}"))
            .add_header("authorization", &admin)
            .await
            .status_code(),
        204
    );
    let log = w.get(&admin, "/api/audit").await.1;
    assert!(!log.to_string().contains("Brief reconnect expected"));
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn post_incident_review_spawns_linked_problem_and_attaches_pir_runbook() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-inc", "name": "IT Incident", "department": "it", "kind": "incident"}),
    )
    .await;
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-pir", "name": "Post-Incident Review", "department": "it", "kind": "problem"}),
    )
    .await;
    w.ok(
        &it,
        "/api/runbooks",
        json!({
            "key": "pir-checklist",
            "title": "Standard PIR Checklist",
            "department": "it",
            "steps": [
                {"key": "timeline", "title": "Compile incident timeline", "department": "it"},
                {"key": "signoff", "title": "Service owner sign-off", "department": "it", "kind": "approval", "depends_on": ["timeline"]}
            ]
        }),
    )
    .await;

    let inc = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-inc", "subject": "Core DNS outage"}),
        )
        .await;
    let inc_id = inc["id"].as_str().unwrap();

    // Declare major incident and resolve it.
    assert_eq!(
        w.server
            .patch(&format!("/api/cases/{inc_id}"))
            .add_header("authorization", &it)
            .json(&json!({"major_incident": true}))
            .await
            .status_code(),
        200
    );
    // Refuses PIR while incident is still open (422).
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{inc_id}/pir"),
            json!({"catalogue_key": "it-pir", "runbook_key": "pir-checklist"}),
        )
        .await
        .0,
        422
    );
    assert_eq!(
        w.server
            .patch(&format!("/api/cases/{inc_id}"))
            .add_header("authorization", &it)
            .json(&json!({"status": "resolved", "resolution_note": "Restored DNS secondary."}))
            .await
            .status_code(),
        200
    );

    // Initiate PIR -> spawns linked Problem case + attaches PIR checklist runbook.
    let pir = w
        .ok(
            &it,
            &format!("/api/cases/{inc_id}/pir"),
            json!({"catalogue_key": "it-pir", "runbook_key": "pir-checklist"}),
        )
        .await;
    let pir_id = pir["pir_case_id"].as_str().unwrap();
    assert_eq!(pir["steps_added"], 2);

    let pir_detail = w.get(&it, &format!("/api/cases/{pir_id}")).await.1;
    assert_eq!(pir_detail["kind"], "problem");
    assert_eq!(
        pir_detail["subject"],
        "Post-Incident Review: Core DNS outage"
    );
    assert_eq!(pir_detail["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(pir_detail["links"][0]["to_case"], inc_id);
    assert_eq!(pir_detail["links"][0]["relation"], "caused_by");

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn connector_background_worker_delivers_signed_runs_and_blocks_ssrf() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-acc", "name": "Account", "department": "it", "kind": "request"}),
    )
    .await;

    // Spin up a local test HTTP receiver to verify signed envelope headers and body.
    let received: std::sync::Arc<tokio::sync::Mutex<Vec<(String, String, String)>>> =
        std::sync::Arc::default();
    let sink = received.clone();
    let receiver_app = axum::Router::new().route(
        "/hook",
        axum::routing::post(move |headers: axum::http::HeaderMap, body: String| {
            let sink = sink.clone();
            async move {
                let sig = headers
                    .get("x-esm-signature")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_owned();
                let ts = headers
                    .get("x-esm-timestamp")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_owned();
                sink.lock().await.push((ts, sig, body));
                axum::http::StatusCode::OK
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let receiver_task = tokio::spawn(async move {
        axum::serve(listener, receiver_app).await.unwrap();
    });

    let (_, conn) = w
        .post(
            &admin,
            "/api/connectors",
            json!({
                "key": "idp-sync",
                "name": "Local IdP Receiver",
                "system_kind": "idp",
                "endpoint_url": format!("http://{addr}/hook"),
                "allowed_departments": ["it"]
            }),
        )
        .await;
    let secret = conn["secret"].as_str().unwrap().to_owned();

    let case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-acc", "subject": "Provision SSO"}),
        )
        .await;
    let case_id = case["id"].as_str().unwrap();

    w.ok(
        &it,
        &format!("/api/cases/{case_id}/connectors/idp-sync/run"),
        json!({
            "action": "create_user",
            "idempotency_key": "deliver-1",
            "payload": {"group": "engineering"}
        }),
    )
    .await;

    // 1. Default SSRF-safe worker refuses loopback (0 delivered). Plain HTTP is allowed here, so
    // only the address check can refuse the listening receiver.
    let blocked = jobs::deliver_connector_runs(&w.database.pool, "acme", false)
        .await
        .unwrap();
    assert_eq!(blocked, 0);
    assert!(received.lock().await.is_empty());

    // Reset next_attempt_at so the controlled test transport can claim and deliver immediately.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query("UPDATE connector_runs SET next_attempt_at = now() - interval '1 minute'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // 2. Deliver through HTTP to the local receiver and verify HMAC signature & status transition.
    let http = reqwest::Client::new();
    let delivered = jobs::deliver_connector_runs_with(&w.database.pool, "acme", move |item| {
        let http = http.clone();
        async move {
            let res = http
                .post(&item.endpoint_url)
                .header("content-type", "application/json")
                .header("x-esm-tenant", "acme")
                .header("x-esm-connector", &item.connector_key)
                .header("x-esm-timestamp", item.timestamp_secs.to_string())
                .header("x-esm-signature", &item.signature)
                .header("idempotency-key", &item.idempotency_key)
                .body(item.body)
                .send()
                .await?;
            res.error_for_status()?;
            Ok(())
        }
    })
    .await
    .unwrap();
    assert_eq!(delivered, 1);

    let got = received.lock().await;
    assert_eq!(got.len(), 1);
    let (ts, sig, body) = &got[0];
    let expected = enterprise_service_management::routes::federation::sign_envelope(
        &secret,
        ts.parse::<i64>().unwrap(),
        body.as_bytes(),
    )
    .unwrap();
    assert_eq!(sig, &expected);
    assert!(body.contains("create_user"));

    let runs = w
        .get(&it, &format!("/api/cases/{case_id}/connectors/runs"))
        .await
        .1;
    assert_eq!(runs["items"][0]["status"], "succeeded");
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);

    receiver_task.abort();
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn secret_key_rotation_reencrypts_webhooks_federation_and_connectors_under_rls() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);

    let wh = w
        .ok(
            &admin,
            "/api/webhooks",
            json!({"url": "https://hooks.example.org/wh", "events": ["case.created"]}),
        )
        .await;
    let wh_secret = wh["secret"].as_str().unwrap().to_owned();

    let (_, peer) = w
        .post(
            &admin,
            "/api/federation/peers",
            json!({
                "peer_key": "south-trust",
                "name": "South Trust",
                "remote_tenant": "south",
                "default_catalogue_key": "new-starter"
            }),
        )
        .await;
    let peer_secret = peer["secret"].as_str().unwrap().to_owned();

    let (_, conn) = w
        .post(
            &admin,
            "/api/connectors",
            json!({
                "key": "sap-erp",
                "name": "SAP ERP",
                "system_kind": "erp",
                "endpoint_url": "https://erp.example.org/hooks/esm"
            }),
        )
        .await;
    let conn_secret = conn["secret"].as_str().unwrap().to_owned();

    let key_a = [0x11u8; 32];
    let key_b = [0x22u8; 32];

    // Step 1: Rotate legacy plaintext secrets -> encrypted under key_a.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    let first = enterprise_service_management::secrets::rotate_in_tx(&mut tx, "acme", &key_a, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(first.webhooks, 1);
    assert_eq!(first.federation_peers, 1);
    assert_eq!(first.connectors, 1);

    // Step 2: Rotate key_a -> key_b with zero downtime.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    let second =
        enterprise_service_management::secrets::rotate_in_tx(&mut tx, "acme", &key_b, Some(&key_a))
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(second.webhooks, 1);
    assert_eq!(second.federation_peers, 1);
    assert_eq!(second.connectors, 1);

    // Verify stored rows are enc:v1:, decrypt under key_b, and reject key_a.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    let stored_wh: String = sqlx::query_scalar("SELECT secret FROM webhooks LIMIT 1")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let stored_peer: String = sqlx::query_scalar("SELECT secret FROM federation_peers LIMIT 1")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let stored_conn: String = sqlx::query_scalar("SELECT secret FROM connectors LIMIT 1")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert!(stored_wh.starts_with("enc:v1:"));
    assert_eq!(
        enterprise_service_management::secrets::open_explicit(&key_b, &stored_wh, "acme:webhook")
            .unwrap(),
        wh_secret
    );
    assert!(
        enterprise_service_management::secrets::open_explicit(&key_a, &stored_wh, "acme:webhook")
            .is_err()
    );
    assert_eq!(
        enterprise_service_management::secrets::open_explicit(
            &key_b,
            &stored_peer,
            "acme:federation"
        )
        .unwrap(),
        peer_secret
    );
    assert_eq!(
        enterprise_service_management::secrets::open_explicit(
            &key_b,
            &stored_conn,
            "acme:connector"
        )
        .unwrap(),
        conn_secret
    );

    // Without ESM_SECRET_KEY configured in test env, POST /api/compliance/rotate-secrets refuses with 422.
    assert_eq!(
        w.server
            .post("/api/compliance/rotate-secrets")
            .add_header("authorization", &admin)
            .await
            .status_code(),
        422
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn federation_background_worker_pushes_signed_envelopes_and_blocks_ssrf() {
    struct CapturedFed {
        remote_tenant: String,
        peer: String,
        ts: String,
        sig: String,
        body: String,
    }
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-fed", "name": "IT Support", "department": "it"}),
    )
    .await;

    let received: std::sync::Arc<tokio::sync::Mutex<Vec<CapturedFed>>> =
        std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new()));
    let sink = received.clone();
    let receiver_app = axum::Router::new().route(
        "/api/federation/inbound",
        axum::routing::post(move |headers: axum::http::HeaderMap, body: String| {
            let sink = sink.clone();
            async move {
                let h = |name: &str| {
                    headers
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_owned()
                };
                sink.lock().await.push(CapturedFed {
                    remote_tenant: h("x-esm-tenant"),
                    peer: h("x-esm-peer"),
                    ts: h("x-esm-federation-timestamp"),
                    sig: h("x-esm-federation-signature"),
                    body,
                });
                (
                    axum::http::StatusCode::CREATED,
                    axum::Json(
                        json!({"action": "created", "case_id": "remote-uuid-1", "case_number": 99}),
                    ),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let receiver_task = tokio::spawn(async move {
        axum::serve(listener, receiver_app).await.unwrap();
    });

    let (_, peer) = w
        .post(
            &admin,
            "/api/federation/peers",
            json!({
                "peer_key": "central-hub",
                "name": "Central Hub",
                "remote_tenant": "central",
                "default_catalogue_key": "it-fed",
                "endpoint_url": format!("http://{addr}/api/federation/inbound")
            }),
        )
        .await;
    let secret = peer["secret"].as_str().unwrap().to_owned();

    let case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-fed", "subject": "Cross-entity VPN outage"}),
        )
        .await;
    let case_id = case["id"].as_str().unwrap();

    w.ok(
        &it,
        &format!("/api/cases/{case_id}/federate"),
        json!({"peer_key": "central-hub", "mode": "co_own", "note": "Need core router check"}),
    )
    .await;

    // 1. Default SSRF-safe worker refuses loopback target. Plain HTTP is allowed here, so only the
    // address check can refuse the listening receiver.
    let blocked = jobs::deliver_federation_events(&w.database.pool, "acme", false)
        .await
        .unwrap();
    assert_eq!(blocked, 0);
    assert!(received.lock().await.is_empty());

    // Reset backoff so controlled test transport can claim and deliver immediately.
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    sqlx::query("UPDATE federation_outbox SET next_attempt_at = now() - interval '1 minute'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // 2. Deliver over HTTP to loopback receiver and verify fresh signature + ack update.
    let http = reqwest::Client::new();
    let delivered = jobs::deliver_federation_events_with(&w.database.pool, "acme", move |item| {
        let http = http.clone();
        async move {
            let res = http
                .post(&item.endpoint_url)
                .header("content-type", "application/json")
                .header("x-esm-tenant", &item.remote_tenant)
                .header("x-esm-peer", &item.source_tenant)
                .header(
                    "x-esm-federation-timestamp",
                    item.timestamp_secs.to_string(),
                )
                .header("x-esm-federation-signature", &item.signature)
                .body(item.body)
                .send()
                .await?;
            let ok = res.error_for_status()?;
            let body: Value = ok.json().await?;
            Ok(jobs::FederationAck {
                case_id: body["case_id"].as_str().map(ToOwned::to_owned),
                case_number: body["case_number"].as_i64(),
            })
        }
    })
    .await
    .unwrap();
    assert_eq!(delivered, 1);

    let got = received.lock().await;
    assert_eq!(got.len(), 1);
    let cap = &got[0];
    assert_eq!(cap.remote_tenant, "central");
    assert_eq!(cap.peer, "acme");
    let expected = enterprise_service_management::routes::federation::sign_envelope(
        &secret,
        cap.ts.parse::<i64>().unwrap(),
        cap.body.as_bytes(),
    )
    .unwrap();
    assert_eq!(cap.sig, expected);
    assert!(cap.body.contains("Cross-entity VPN outage"));

    let links = w
        .get(&it, &format!("/api/cases/{case_id}/federation"))
        .await
        .1;
    assert_eq!(links["items"][0]["delivery_status"], "delivered");
    assert_eq!(links["items"][0]["remote_case_number"], 99);
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);

    receiver_task.abort();
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn attachments_enforce_visibility_malware_checks_erasure_and_dsar() {
    use base64::Engine as _;

    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let hr_admin = w.who("hana", "acme", &["dept=hr", "access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-att", "name": "IT Support", "department": "it"}),
    )
    .await;
    let it_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-att", "subject": "Monitor flicker"}),
        )
        .await;
    let it_case_id = it_case["id"].as_str().unwrap();

    // Restricted HR case (invisible to IT and non-HR admin).
    let hr_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "HR contract", "form": {"name": "Bob"}}),
        )
        .await;
    let hr_case_id = hr_case["id"].as_str().unwrap();

    let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);

    // 1. Reject disallowed MIME (HTML/SVG), magic-byte mismatch, and EICAR signature.
    assert_eq!(
        w.post(
            &employee,
            &format!("/api/cases/{it_case_id}/attachments"),
            json!({"filename": "x.html", "content_type": "text/html", "data_base64": b64(b"<script>")})
        )
        .await
        .0,
        422
    );
    assert_eq!(
        w.post(
            &employee,
            &format!("/api/cases/{it_case_id}/attachments"),
            json!({"filename": "fake.pdf", "content_type": "application/pdf", "data_base64": b64(b"not a pdf")})
        )
        .await
        .0,
        422
    );
    assert_eq!(
        w.post(
            &employee,
            &format!("/api/cases/{it_case_id}/attachments"),
            json!({
                "filename": "eicar.txt",
                "content_type": "text/plain",
                "data_base64": b64(b"X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*")
            })
        )
        .await
        .0,
        422
    );

    // 2. Upload a valid PDF to the IT case and a PNG to the restricted HR case.
    let (st, att) = w
        .post(
            &employee,
            &format!("/api/cases/{it_case_id}/attachments"),
            json!({
                "filename": "invoice.pdf",
                "content_type": "application/pdf",
                "data_base64": b64(b"%PDF-1.7\nhello")
            }),
        )
        .await;
    assert_eq!(st, 201);
    let att_id = att["id"].as_str().unwrap();

    let (st_hr, hr_att) = w
        .post(
            &employee,
            &format!("/api/cases/{hr_case_id}/attachments"),
            json!({
                "filename": "id-card.png",
                "content_type": "image/png",
                "data_base64": b64(b"\x89PNG\r\n\x1a\npngdata")
            }),
        )
        .await;
    assert_eq!(st_hr, 201);
    let hr_att_id = hr_att["id"].as_str().unwrap();

    // 3. Download checks headers and enforces 404 on restricted case attachment for IT.
    let dl = w
        .server
        .get(&format!("/api/attachments/{att_id}"))
        .add_header("authorization", &it)
        .await;
    assert_eq!(dl.status_code(), 200);
    assert_eq!(dl.header("content-type"), "application/pdf");
    assert_eq!(dl.header("x-content-type-options"), "nosniff");
    assert!(
        dl.header("content-disposition")
            .to_str()
            .unwrap()
            .contains("attachment; filename=\"invoice.pdf\"")
    );
    assert_eq!(dl.as_bytes().as_ref(), b"%PDF-1.7\nhello");

    assert_eq!(
        w.server
            .get(&format!("/api/attachments/{hr_att_id}"))
            .add_header("authorization", &it)
            .await
            .status_code(),
        404
    );

    // 4. DSAR export includes attachment metadata for visible IT case, omits restricted HR case.
    let (_, dsar) = w.get(&admin, "/api/compliance/dsar/bob").await;
    assert_eq!(dsar["restricted_departments_omitted"], json!(["hr"]));
    assert_eq!(
        dsar["cases"][0]["attachments"][0]["filename"],
        "invoice.pdf"
    );

    // 5. Knowledge article attachment respects draft/published visibility.
    let art = w
        .ok(
            &it,
            "/api/knowledge",
            json!({"department": "it", "title": "Printer guide", "body": "See PDF."}),
        )
        .await;
    let article_id = art["id"].as_str().unwrap();
    let (kb_st, kb_att) = w
        .post(
            &it,
            &format!("/api/knowledge/{article_id}/attachments"),
            json!({"filename": "guide.txt", "content_type": "text/plain", "data_base64": b64(b"step 1")}),
        )
        .await;
    assert_eq!(kb_st, 201);
    let kb_att_id = kb_att["id"].as_str().unwrap();
    assert_eq!(
        w.server
            .get(&format!("/api/attachments/{kb_att_id}"))
            .add_header("authorization", &employee)
            .await
            .status_code(),
        200
    );

    // 6. Case erasure cascade-deletes the restricted case's attachment cleanly.
    let hr_num = hr_case["number"].as_i64().unwrap();
    w.server
        .patch(&format!("/api/cases/{hr_case_id}"))
        .add_header("authorization", &hr_admin)
        .json(&json!({"status": "cancelled"}))
        .await
        .assert_status_ok();
    assert_eq!(
        w.post(
            &hr_admin,
            &format!("/api/cases/{hr_case_id}/erase"),
            json!({"number": hr_num})
        )
        .await
        .0,
        200
    );
    assert_eq!(
        w.server
            .get(&format!("/api/attachments/{hr_att_id}"))
            .add_header("authorization", &hr_admin)
            .await
            .status_code(),
        404
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn document_upload_extracts_pdf_and_csv_fields_without_storing_files() {
    use base64::Engine as _;

    let w = world().await;
    w.set_up("acme").await;
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);

    // Non-staff is refused.
    assert_eq!(
        w.post(
            &employee,
            "/api/documents/extract/upload",
            json!({"filename": "inv.txt", "content_type": "text/plain", "data_base64": b64(b"Invoice No: INV-1")})
        )
        .await
        .0,
        403
    );

    // Valid text-stream PDF extracts invoice fields cleanly.
    let pdf = b"%PDF-1.4\nBT\n(Invoice No: INV-7744) Tj\n(Date: 2027-03-01) Tj\n(Total due: GBP 880.50) Tj\nET\n";
    let (st, res) = w
        .post(
            &it,
            "/api/documents/extract/upload",
            json!({"filename": "march-invoice.pdf", "content_type": "application/pdf", "data_base64": b64(pdf)}),
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(res["source"], "pdf");
    let fields = res["fields"].as_array().unwrap();
    assert!(
        fields
            .iter()
            .any(|f| f["field"] == "invoice_number" && f["value"] == "INV-7744")
    );
    assert!(
        fields
            .iter()
            .any(|f| f["field"] == "total" && f["value"] == "GBP 880.50")
    );

    // Fake PDF header is refused with 422.
    assert_eq!(
        w.post(
            &it,
            "/api/documents/extract/upload",
            json!({"filename": "bad.pdf", "content_type": "application/pdf", "data_base64": b64(b"not pdf")})
        )
        .await
        .0,
        422
    );

    // Plain CSV HR form extracts starter details.
    let csv = b"Starter name: Clara Evans\nStart date: 2027-04-01\nEmail: clara@example.org\n";
    let (st_csv, csv_res) = w
        .post(
            &it,
            "/api/documents/extract/upload",
            json!({"filename": "starter.csv", "content_type": "text/csv", "data_base64": b64(csv)}),
        )
        .await;
    assert_eq!(st_csv, 200);
    assert_eq!(csv_res["source"], "text");
    assert!(
        csv_res["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["field"] == "employee_name" && f["value"] == "Clara Evans")
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn opt_in_local_semantic_dedup_finds_paraphrased_cases_without_leaking_restricted() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-sem", "name": "IT Support", "department": "it"}),
    )
    .await;
    let c1 = w
        .ok(
            &employee,
            "/api/requests",
            json!({
                "catalogue_key": "it-sem",
                "subject": "Laptop display keeps flickering after docking",
                "description": "External monitor flickers every few seconds when docked."
            }),
        )
        .await;
    let c1_id = c1["id"].as_str().unwrap();

    // Restricted HR case with matching phrase must NEVER leak to IT semantic duplicates.
    w.ok(
        &employee,
        "/api/requests",
        json!({
            "catalogue_key": "new-starter",
            "subject": "Laptop display keeps flickering for confidential grievance",
            "form": {"name": "Bob"}
        }),
    )
    .await;

    // Off by default.
    let (_, before) = w
        .post(
            &it,
            "/api/cases/triage",
            json!({"subject": "My laptop screen flickers whenever docked"}),
        )
        .await;
    assert_eq!(before["semantic_enabled"], false);
    assert_eq!(before["semantic_duplicates"].as_array().unwrap().len(), 0);

    // Non-admin cannot toggle; admin opts in.
    assert_eq!(
        w.server
            .put("/api/settings/semantic")
            .add_header("authorization", &it)
            .json(&json!({"enabled": true}))
            .await
            .status_code(),
        403
    );
    assert_eq!(
        w.server
            .put("/api/settings/semantic")
            .add_header("authorization", &admin)
            .json(&json!({"enabled": true}))
            .await
            .status_code(),
        200
    );

    // Enabled: finds paraphrased IT case via local cosine similarity, excludes restricted HR case.
    let (_, after) = w
        .post(
            &it,
            "/api/cases/triage",
            json!({"subject": "My laptop screen flickers whenever docked"}),
        )
        .await;
    assert_eq!(after["semantic_enabled"], true);
    let dups = after["semantic_duplicates"].as_array().unwrap();
    assert_eq!(dups.len(), 1);
    assert_eq!(dups[0]["id"], c1_id);
    assert!(dups[0]["similarity"].as_f64().unwrap() >= 0.3);
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

/// The text a base64 value holds.
fn base64_decode(text: &str) -> String {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text)
        .unwrap();
    String::from_utf8(bytes).unwrap()
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn graph_mail_worker_polls_unread_messages_threads_replies_and_sends_outbound() {
    use enterprise_service_management::mail_worker::{GraphMailConfig, sync};

    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let scim = w.who("idp", "acme", &["access=admin"]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-mail", "name": "IT Support", "department": "it"}),
    )
    .await;
    w.ok(
        &scim,
        "/scim/v2/Users",
        json!({
            "userName": "bob",
            "displayName": "Bob Jones",
            "emails": [{"value": "bob@example.org", "primary": true}],
            "active": true
        }),
    )
    .await;

    let marked_read = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
    let sent_mail = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
    let read_sink = marked_read.clone();
    let send_sink = sent_mail.clone();
    let unread = std::sync::Arc::new(tokio::sync::Mutex::new(true));
    let unread_flag = unread.clone();

    let raw_mime = concat!(
        "Authentication-Results: spf=pass; dmarc=pass action=none header.from=example.org\r\n",
        "From: bob@example.org\r\n",
        "To: desk@example.org\r\n",
        "Subject: Laptop charger broken\r\n",
        "Message-ID: <graph-msg-1@example.org>\r\n",
        "\r\n",
        "My USB-C charger stopped working.\r\n"
    );

    let mock_graph = axum::Router::new()
        .route(
            "/users/{mailbox}/mailFolders/Inbox/messages",
            axum::routing::get(move || {
                let unread_flag = unread_flag.clone();
                async move {
                    if *unread_flag.lock().await {
                        axum::Json(json!({
                            "value": [{
                                "id": "m1",
                                "from": {"emailAddress": {"address": "bob@example.org"}}
                            }]
                        }))
                    } else {
                        axum::Json(json!({"value": []}))
                    }
                }
            }),
        )
        .route(
            "/users/{mailbox}/messages/{id}/$value",
            axum::routing::get(move || async move { raw_mime }),
        )
        .route(
            "/users/{mailbox}/messages/{id}",
            axum::routing::patch(
                move |axum::extract::Path((_, id)): axum::extract::Path<(String, String)>| {
                    let read_sink = read_sink.clone();
                    let unread = unread.clone();
                    async move {
                        read_sink.lock().await.push(id);
                        *unread.lock().await = false;
                        axum::http::StatusCode::OK
                    }
                },
            ),
        )
        .route(
            "/users/{mailbox}/sendMail",
            axum::routing::post(move |body: String| {
                let send_sink = send_sink.clone();
                async move {
                    send_sink.lock().await.push(base64_decode(&body));
                    axum::http::StatusCode::ACCEPTED
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, mock_graph).await.unwrap();
    });

    let cfg = GraphMailConfig {
        tenant: "acme".to_owned(),
        mailbox: "desk@example.org".to_owned(),
        catalogue_key: "it-mail".to_owned(),
        gateway_id: "graph-worker".to_owned(),
        api_base: format!("http://{addr}"),
        bearer_token: "test-graph-token".to_owned(),
    };
    let http = loopback_client();

    // Cycle 1: ingest unread Graph message and mark it read.
    let first = sync(&w.database.pool, &cfg, &http).await.unwrap();
    assert_eq!(first.ingested, 1);
    assert_eq!(first.sent, 0);
    assert_eq!(marked_read.lock().await.as_slice(), &["m1"]);

    // Find the created case and post a public agent reply by email.
    let (_, cases) = w.get(&it, "/api/cases").await;
    let case_id = cases[0]["id"].as_str().unwrap();
    let (_, detail) = w.get(&it, &format!("/api/cases/{case_id}")).await;
    assert_eq!(detail["subject"], "Laptop charger broken");
    assert_eq!(detail["channel"], "email");
    assert_eq!(detail["can_email"], true);
    w.ok(
        &it,
        &format!("/api/cases/{case_id}/comments"),
        json!({"body": "Replacement charger ordered.", "internal": false, "email_reply": true}),
    )
    .await;

    // Cycle 2: dispatch queued outbound reply via Graph sendMail and mark delivered.
    let second = sync(&w.database.pool, &cfg, &http).await.unwrap();
    assert_eq!(second.ingested, 0);
    assert_eq!(second.sent, 1);
    let sent = sent_mail.lock().await;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("To: bob@example.org\r\n"), "{}", sent[0]);
    let (_, text) = sent[0].split_once("\r\n\r\n").unwrap();
    assert_eq!(base64_decode(text.trim()), "Replacement charger ordered.");
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);

    server.abort();
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn ai_policy_adapter_and_guardrailed_actions_enforce_opt_in_restricted_gate_and_approval() {
    use enterprise_service_management::auth::Caller;
    use enterprise_service_management::routes::ai::assist;

    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let hr = w.who("hana", "acme", &["dept=hr"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-ai", "name": "IT Support", "department": "it"}),
    )
    .await;
    let it_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-ai", "subject": "VPN drops every hour"}),
        )
        .await;
    let it_case_id = it_case["id"].as_str().unwrap();
    // Internal staff note must NEVER be sent to the AI provider.
    w.ok(
        &it,
        &format!("/api/cases/{it_case_id}/comments"),
        json!({"body": "SECRET INTERNAL STAFF NOTE", "internal": true}),
    )
    .await;

    let hr_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "Restricted HR case", "form": {"name": "Bob"}}),
        )
        .await;
    let hr_case_id = hr_case["id"].as_str().unwrap();

    // 1. Default OFF: policy returns enabled=false and assist/actions refuse with 422.
    let (_, initial) = w.get(&admin, "/api/ai/policy").await;
    assert_eq!(initial["enabled"], false);
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{it_case_id}/ai/assist"),
            json!({"mode": "summary"})
        )
        .await
        .0,
        422
    );

    // 2. Spin up a local mock OpenAI-compatible server capturing prompts.
    let seen_prompts = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<Value>::new()));
    let prompt_sink = seen_prompts.clone();
    let llm_app = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |axum::Json(body): axum::Json<Value>| {
            let prompt_sink = prompt_sink.clone();
            async move {
                prompt_sink.lock().await.push(body);
                axum::Json(json!({
                    "choices": [{"message": {"content": "Summary: VPN disconnects hourly; check session timeout."}}]
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let llm_task = tokio::spawn(async move {
        axum::serve(listener, llm_app).await.unwrap();
    });

    // Admin enables tenant AI policy with allow_restricted=false and narrow tool allow-list.
    assert_eq!(
        w.server
            .put("/api/ai/policy")
            .add_header("authorization", &admin)
            .json(&json!({
                "enabled": true,
                "provider_url": format!("http://{addr}/v1/chat/completions"),
                "model": "sovereign-llm-v1",
                "api_key": "sk-tenant-secret-123",
                "allow_restricted": false,
                "allowed_tools": ["set_priority", "draft_kb"],
                "max_actions_per_day": 1
            }))
            .await
            .status_code(),
        200
    );
    // GET never leaks api_key.
    let (_, after_put) = w.get(&admin, "/api/ai/policy").await;
    assert_eq!(after_put["has_api_key"], true);
    assert!(after_put.get("api_key").is_none());

    // 3. Default HTTP handler refuses loopback (SSRF protection -> 502).
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{it_case_id}/ai/assist"),
            json!({"mode": "summary"})
        )
        .await
        .0,
        502
    );

    // 4. Restricted HR case is blocked even for HR staff while allow_restricted=false.
    assert_eq!(
        w.post(
            &hr,
            &format!("/api/cases/{hr_case_id}/ai/assist"),
            json!({"mode": "summary"})
        )
        .await
        .0,
        422
    );

    // 5. Controlled test transport verifies OpenAI-compatible prompt excludes internal notes.
    let it_caller = Caller {
        sub: "ian".to_owned(),
        tenant: "acme".to_owned(),
        departments: ["it".to_owned()].into_iter().collect(),
        admin: false,
        service: false,
    };
    let assisted = assist(
        &w.database.pool,
        &it_caller,
        it_case_id.parse().unwrap(),
        "summary",
        &loopback_client(),
    )
    .await
    .unwrap();
    assert!(
        assisted["output"]
            .as_str()
            .unwrap()
            .contains("VPN disconnects hourly")
    );
    let captured = seen_prompts.lock().await;
    assert_eq!(captured.len(), 1);
    let prompt_str = captured[0].to_string();
    assert!(prompt_str.contains("VPN drops every hour"));
    assert!(!prompt_str.contains("SECRET INTERNAL STAFF NOTE"));

    // 6. Disallowed tool refused; allow-listed tool creates pending proposal; daily cap blocks 2nd.
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{it_case_id}/ai/actions"),
            json!({"tool": "assign_case", "arguments": {"assignee": "ian"}})
        )
        .await
        .0,
        422
    );
    let (p_st, prop) = w
        .post(
            &it,
            &format!("/api/cases/{it_case_id}/ai/actions"),
            json!({
                "tool": "set_priority",
                "arguments": {"priority": "high"},
                "rationale": "Recurring VPN outage affects remote staff"
            }),
        )
        .await;
    assert_eq!(p_st, 201);
    let action_id = prop["id"].as_str().unwrap();

    // Daily cap = 1 blocks a second proposal.
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{it_case_id}/ai/actions"),
            json!({"tool": "draft_kb", "arguments": {"title": "VPN", "body": "Fix"}})
        )
        .await
        .0,
        422
    );

    // Case priority is STILL normal before human approval.
    assert_eq!(
        w.get(&it, &format!("/api/cases/{it_case_id}")).await.1["priority"],
        "normal"
    );

    // A second agent approves the proposal -> priority updates atomically; re-deciding is refused.
    let lead = w.who("ivy", "acme", &["dept=it"]);
    assert_eq!(
        w.post(
            &lead,
            &format!("/api/cases/{it_case_id}/ai/actions/{action_id}/decide"),
            json!({"decision": "approve"})
        )
        .await
        .0,
        200
    );
    assert_eq!(
        w.get(&it, &format!("/api/cases/{it_case_id}")).await.1["priority"],
        "high"
    );
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{it_case_id}/ai/actions/{action_id}/decide"),
            json!({"decision": "reject"})
        )
        .await
        .0,
        422
    );

    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    llm_task.abort();
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn case_merge_links_duplicate_closes_source_and_refuses_cross_department_merge() {
    let w = world().await;
    w.set_up("acme").await;
    let admin = w.who("ada", "acme", &["access=admin"]);
    let it = w.who("ian", "acme", &["dept=it"]);
    let employee = w.who("bob", "acme", &[]);

    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "it-mrg", "name": "IT Help", "department": "it"}),
    )
    .await;
    let primary = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-mrg", "subject": "Wi-Fi down on floor 2"}),
        )
        .await;
    let dup = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "it-mrg", "subject": "Second ticket about floor 2 Wi-Fi"}),
        )
        .await;
    let hr_case = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "new-starter", "subject": "HR onboarding", "form": {"name": "Bob"}}),
        )
        .await;
    let (primary_id, dup_id, hr_id) = (
        primary["id"].as_str().unwrap(),
        dup["id"].as_str().unwrap(),
        hr_case["id"].as_str().unwrap(),
    );

    // Self-merge refused, requester refused, unseen restricted HR target returns 404.
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{dup_id}/merge"),
            json!({"target_case_id": dup_id})
        )
        .await
        .0,
        422
    );
    assert_eq!(
        w.post(
            &employee,
            &format!("/api/cases/{dup_id}/merge"),
            json!({"target_case_id": primary_id})
        )
        .await
        .0,
        403
    );
    w.ok(
        &admin,
        "/api/catalogue",
        json!({"key": "hr-priv", "name": "HR Confidential", "department": "hr"}),
    )
    .await;
    let hr_private = w
        .ok(
            &employee,
            "/api/requests",
            json!({"catalogue_key": "hr-priv", "subject": "Confidential HR matter"}),
        )
        .await;
    let hr_private_id = hr_private["id"].as_str().unwrap();

    // Task-only HR target returns 403; completely unseen restricted HR target returns 404.
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{dup_id}/merge"),
            json!({"target_case_id": hr_id})
        )
        .await
        .0,
        403
    );
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{dup_id}/merge"),
            json!({"target_case_id": hr_private_id})
        )
        .await
        .0,
        404
    );

    // Valid same-department merge links duplicate_of, adds cross-reference comments, and closes source.
    let (st, res) = w
        .post(
            &it,
            &format!("/api/cases/{dup_id}/merge"),
            json!({"target_case_id": primary_id, "note": "Same outage."}),
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(res["status"], "closed");

    let dup_detail = w.get(&it, &format!("/api/cases/{dup_id}")).await.1;
    assert_eq!(dup_detail["status"], "closed");
    assert_eq!(dup_detail["links"][0]["to_case"], primary_id);
    assert_eq!(dup_detail["links"][0]["relation"], "duplicate_of");

    let primary_detail = w.get(&it, &format!("/api/cases/{primary_id}")).await.1;
    assert!(
        primary_detail["comments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["internal"] == true && c["body"].as_str().unwrap().contains("Same outage."))
    );

    // Merging an already closed source is refused.
    assert_eq!(
        w.post(
            &it,
            &format!("/api/cases/{dup_id}/merge"),
            json!({"target_case_id": primary_id})
        )
        .await
        .0,
        422
    );
    assert_eq!(w.get(&admin, "/api/audit/verify").await.1["intact"], true);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn config_promotion_exports_from_uat_dry_runs_and_imports_cleanly_into_prod() {
    let w = world().await;
    w.set_up("uat").await;
    let uat_admin = w.who("ada", "uat", &["access=admin"]);
    let uat_emp = w.who("bob", "uat", &[]);
    let prod_admin = w.who("ada", "prod", &["access=admin"]);
    let prod_it = w.who("ian", "prod", &["dept=it"]);

    // Seed UAT with a case and webhook secret — neither may ever appear in exported config.
    w.ok(
        &uat_admin,
        "/api/webhooks",
        json!({"url": "https://uat.example.org/wh", "events": ["case.created"]}),
    )
    .await;
    w.ok(
        &uat_emp,
        "/api/requests",
        json!({"catalogue_key": "new-starter", "subject": "UAT secret employee case", "form": {"name": "Bob"}}),
    )
    .await;

    let (st, mut exported) = w.get(&uat_admin, "/api/config/export").await;
    assert_eq!(st, 200);
    let dumped = exported.to_string();
    assert!(!dumped.contains("UAT secret employee case"));
    assert!(!dumped.contains("whsec_"));
    // Remove exported_at metadata wrapper field before passing bundle into import.
    exported.as_object_mut().unwrap().remove("exported_at");

    // Ensure prod tenant exists before dry-run preview.
    sqlx::query("INSERT INTO tenants (id) VALUES ('prod') ON CONFLICT DO NOTHING")
        .execute(&w.database.pool)
        .await
        .unwrap();

    // Non-admin refused.
    assert_eq!(
        w.post(
            &prod_it,
            "/api/config/import",
            json!({"dry_run": true, "bundle": exported})
        )
        .await
        .0,
        403
    );

    // Dry run validates and reports counts without mutating prod.
    let (dry_st, dry_res) = w
        .post(
            &prod_admin,
            "/api/config/import",
            json!({"dry_run": true, "bundle": exported}),
        )
        .await;
    assert_eq!(dry_st, 200, "{dry_res}");
    assert_eq!(dry_res["dry_run"], true);
    assert_eq!(dry_res["summary"]["departments"], 2);
    assert_eq!(
        w.get(&prod_admin, "/api/departments")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // Real import applies departments, workflows, and catalogue idempotently.
    let (app_st, app_res) = w
        .post(
            &prod_admin,
            "/api/config/import",
            json!({"dry_run": false, "bundle": exported}),
        )
        .await;
    assert_eq!(app_st, 200);
    assert_eq!(app_res["dry_run"], false);
    assert_eq!(app_res["summary"]["workflows_published"], 1);
    assert_eq!(
        w.get(&prod_admin, "/api/departments")
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Second identical import is idempotent (0 new workflow versions published).
    let (re_st, re_res) = w
        .post(
            &prod_admin,
            "/api/config/import",
            json!({"dry_run": false, "bundle": exported}),
        )
        .await;
    assert_eq!(re_st, 200);
    assert_eq!(re_res["summary"]["workflows_published"], 0);
    assert_eq!(
        w.get(&prod_admin, "/api/audit/verify").await.1["intact"],
        true
    );
    w.database.close().await;
}
