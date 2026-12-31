//! Regression tests for security and data findings of the 31 December 2026 audit.
//! `#[ignore]`d like `main.rs`: they need `AXA_TEST_DB_URL`.

// Each test is a story read top to bottom.
#![allow(clippy::too_many_lines)]

use axa::{
    AppContext, Environment,
    config::{Config, Defaults},
};
use axa_test::{paseto::TestKeys, postgres::TestDatabase};
use axum_test::TestServer;
use enterprise_service_management::{MIGRATOR, app};
use serde_json::{Value, json};

struct World {
    server: TestServer,
    database: TestDatabase,
    keys: TestKeys,
}

fn context(environment: Environment, database: &TestDatabase, vars: &[(&str, &str)]) -> AppContext {
    let defaults = Defaults {
        database: "esm",
        ..Defaults::default()
    };
    let config = Config::from_lookup(&Environment::Test, &defaults, |name| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_owned())
    })
    .unwrap();
    AppContext::new(environment, database.pool.clone(), config)
}

async fn world() -> World {
    world_in(Environment::Test).await
}

async fn world_in(environment: Environment) -> World {
    let database = TestDatabase::new(&MIGRATOR).await.unwrap();
    let ctx = context(environment, &database, &[]);
    let keys = TestKeys::new();
    let verifier = keys.verifier("authentication-service", "main-x-service");
    let server = TestServer::new(app::router(&ctx, verifier).unwrap());
    World {
        server,
        database,
        keys,
    }
}

impl World {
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

    async fn call(&self, method: &str, who: &str, path: &str, body: Value) -> (u16, Value) {
        call(&self.server, method, who, path, body).await
    }

    async fn ok(&self, method: &str, who: &str, path: &str, body: Value) -> Value {
        let (status, value) = self.call(method, who, path, body).await;
        assert!(status < 300, "{method} {path}: {status} {value}");
        value
    }

    /// Tenant `acme` with an open IT department, its administrator `boss`, its agent `ian`, and the
    /// catalogue item `fault`.
    async fn base(&self) -> (String, String) {
        let admin = self.who("boss", "acme", &["access=admin", "dept=it"]);
        let agent = self.who("ian", "acme", &["dept=it"]);
        self.ok(
            "POST",
            &admin,
            "/api/departments",
            json!({"key": "it", "name": "IT"}),
        )
        .await;
        self.ok(
            "POST",
            &admin,
            "/api/catalogue",
            json!({"key": "fault", "name": "Fault", "department": "it", "kind": "incident"}),
        )
        .await;
        (admin, agent)
    }

    /// A restricted HR department with catalogue item `query`; returns its administrator and agent.
    async fn restricted_hr(&self) -> (String, String) {
        let admin = self.who("hana", "acme", &["access=admin", "dept=hr"]);
        let agent = self.who("henry", "acme", &["dept=hr"]);
        self.ok(
            "POST",
            &admin,
            "/api/departments",
            json!({"key": "hr", "name": "HR", "restricted": true}),
        )
        .await;
        self.ok(
            "POST",
            &admin,
            "/api/catalogue",
            json!({"key": "query", "name": "Query", "department": "hr", "kind": "incident"}),
        )
        .await;
        (admin, agent)
    }

    async fn raise(&self, who: &str, key: &str) -> String {
        self.ok(
            "POST",
            who,
            "/api/requests",
            json!({"catalogue_key": key, "subject": "Subject"}),
        )
        .await["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// One value, read as the tenant.
    async fn read<T>(&self, tenant: &str, query: &'static str) -> T
    where
        T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send + Unpin,
    {
        let mut tx = enterprise_service_management::db::begin(&self.database.pool, tenant)
            .await
            .unwrap();
        sqlx::query_scalar(query).fetch_one(&mut *tx).await.unwrap()
    }
}

async fn call(
    server: &TestServer,
    method: &str,
    who: &str,
    path: &str,
    body: Value,
) -> (u16, Value) {
    let request = match method {
        "GET" => server.get(path),
        "PUT" => server.put(path),
        "PATCH" => server.patch(path),
        "DELETE" => server.delete(path),
        _ => server.post(path),
    }
    .add_header("authorization", who);
    let response = if matches!(method, "GET" | "DELETE") {
        request.await
    } else {
        request.json(&body).await
    };
    (
        response.status_code().as_u16(),
        serde_json::from_str(&response.text()).unwrap_or(Value::Null),
    )
}

fn b64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn text_file(content: &[u8]) -> Value {
    json!({"filename": "note.txt", "content_type": "text/plain", "data_base64": b64(content)})
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn the_allow_list_judges_the_trusted_proxy_address_and_covers_admin_routes() {
    use axum::extract::ConnectInfo;
    use enterprise_service_management::{auth::Auth, ip_allowlist::AllowList};
    use std::net::SocketAddr;

    let w = world().await;
    let (admin, _) = w.base().await;
    // 192.0.2.1 is the one trusted proxy, such as the web UI's server.
    let from = |peer: [u8; 4]| {
        let verifier = w.keys.verifier("authentication-service", "main-x-service");
        let ctx = context(
            Environment::Test,
            &w.database,
            &[("TRUSTED_PROXIES", "192.0.2.1")],
        );
        let list = AllowList::parse("10.20.0.0/16").unwrap();
        let app = app::router(&ctx, Auth::from(verifier).with_ip_allowlist(list))
            .unwrap()
            .layer(axum::Extension(ConnectInfo(SocketAddr::from((peer, 4000)))));
        TestServer::new(app)
    };
    let outside = from([203, 0, 113, 9]);
    let proxy = from([192, 0, 2, 1]);
    let inside = from([10, 20, 0, 5]);
    let status = async |server: &TestServer, path: &str, header: &str, value: &str| {
        server
            .get(path)
            .add_header("authorization", &admin)
            .add_header(
                axum::http::HeaderName::from_bytes(header.as_bytes()).unwrap(),
                axum::http::HeaderValue::from_str(value).unwrap(),
            )
            .await
            .status_code()
            .as_u16()
    };

    // A caller that is not a trusted proxy cannot name its own address.
    for header in ["x-forwarded-for", "x-real-ip"] {
        for path in ["/api/audit", "/api/config/export"] {
            assert_eq!(
                status(&outside, path, header, "10.20.1.1").await,
                403,
                "{header} {path}"
            );
        }
    }
    // The proxy appends what it saw: only the rightmost untrusted entry counts.
    let forged = "10.20.1.1, 203.0.113.9";
    assert_eq!(
        status(&proxy, "/api/audit", "x-forwarded-for", forged).await,
        403
    );
    assert_eq!(
        status(&proxy, "/api/audit", "x-forwarded-for", "10.20.4.4").await,
        200
    );
    assert_eq!(
        status(&inside, "/api/config/export", "x-unused", "1").await,
        200
    );

    // Every route that needs an administrator, not only the listed prefixes.
    for (method, path, body) in [
        ("GET", "/api/config/export", Value::Null),
        (
            "POST",
            "/api/config/import",
            json!({"bundle": {"schema_version": 1}}),
        ),
        ("GET", "/api/ai/policy", Value::Null),
        ("PUT", "/api/ai/policy", json!({"enabled": false})),
        ("GET", "/api/settings/semantic", Value::Null),
        (
            "PUT",
            "/api/retention",
            json!({"department": "it", "retention_days": 30}),
        ),
        ("POST", "/api/departments", json!({"key": "x", "name": "X"})),
        (
            "POST",
            "/api/catalogue",
            json!({"key": "x", "name": "X", "department": "it"}),
        ),
        ("DELETE", "/api/catalogue/fault", Value::Null),
        ("PUT", "/api/languages", json!({"primary_language": "cy"})),
        ("POST", "/api/starter-packs/it/apply", json!({})),
    ] {
        let (code, value) = call(&outside, method, &admin, path, body).await;
        assert_eq!(code, 403, "{method} {path}: {value}");
    }
    // Nor does the administrator's right to write any department's configuration.
    let olive = w.who("olive", "acme", &["access=admin"]);
    for (path, body) in [
        (
            "/api/flows",
            json!({"key": "f", "title": "F", "department": "it", "start_node": "a",
            "nodes": [{"id": "a", "prompt": "p", "resolution": "r"}]}),
        ),
        (
            "/api/runbooks",
            json!({"key": "r", "title": "R", "department": "it",
            "steps": [{"key": "do", "title": "Do", "department": "it"}]}),
        ),
        (
            "/api/macros",
            json!({"department": "it", "name": "M", "body": "B"}),
        ),
    ] {
        let (code, value) = call(&outside, "POST", &olive, path, body.clone()).await;
        assert_eq!(code, 403, "{path}: {value}");
        let (code, value) = call(&inside, "POST", &olive, path, body).await;
        assert!(code < 300, "{path}: {code} {value}");
    }
    // What needs no administrator stays open.
    for path in ["/api/me", "/api/cases", "/api/catalogue"] {
        assert_eq!(
            call(&outside, "GET", &admin, path, Value::Null).await.0,
            200,
            "{path}"
        );
    }
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_draft_from_a_restricted_case_stays_inside_its_department() {
    let w = world().await;
    let (boss, _) = w.base().await;
    let (hr_admin, hr) = w.restricted_hr().await;
    let rita = w.who("rita", "acme", &[]);
    let made = w
        .ok(
            "POST",
            &rita,
            "/api/requests",
            json!({"catalogue_key": "query", "subject": "SECRETSUBJECT", "description": "SECRETBODY"}),
        )
        .await;
    let case = format!("/api/cases/{}", made["id"].as_str().unwrap());
    assert_eq!(w.call("GET", &boss, &case, Value::Null).await.0, 404);
    w.ok("PATCH", &hr, &case, json!({"status": "in_progress"}))
        .await;
    w.ok("PATCH", &hr, &case, json!({"status": "resolved"}))
        .await;
    let draft = w
        .ok("POST", &hr, &format!("{case}/draft-article"), json!({}))
        .await;
    let draft = draft["id"].as_str().unwrap();
    w.ok(
        "POST",
        &hr,
        &format!("/api/knowledge/{draft}/attachments"),
        text_file(b"SECRETFILE"),
    )
    .await;

    let all = "/api/knowledge?all=true";
    assert!(
        w.ok("GET", &hr, all, Value::Null)
            .await
            .to_string()
            .contains("SECRETBODY")
    );
    // An administrator outside the department learns nothing and changes nothing.
    let listed = w.ok("GET", &boss, all, Value::Null).await.to_string();
    assert!(!listed.contains("SECRET"), "{listed}");
    let overwrite = json!({"title": "Mine", "body": "Mine", "department": "it", "published": true});
    assert_eq!(
        w.call("PUT", &boss, &format!("/api/knowledge/{draft}"), overwrite)
            .await
            .0,
        404
    );
    let files = format!("/api/knowledge/{draft}/attachments");
    assert_eq!(w.call("GET", &boss, &files, Value::Null).await.0, 404);
    assert_eq!(w.call("POST", &boss, &files, text_file(b"x")).await.0, 404);

    // Erasing the case erases the draft made from it.
    let number = made["number"].as_i64().unwrap();
    w.ok("PATCH", &hr, &case, json!({"status": "closed"})).await;
    w.ok(
        "POST",
        &hr_admin,
        &format!("{case}/erase"),
        json!({"number": number}),
    )
    .await;
    let left = w.ok("GET", &hr, all, Value::Null).await.to_string();
    assert!(!left.contains("SECRET"), "{left}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_very_long_guided_flow_is_refused_and_does_not_stop_the_service() {
    let w = world().await;
    let (_, agent) = w.base().await;
    let chain = |n: usize| {
        let mut nodes: Vec<Value> = (0..n - 1)
            .map(|i| {
                json!({"id": format!("n{i:05}"), "prompt": "p",
                    "options": [{"label": "a", "next": format!("n{:05}", i + 1)}]})
            })
            .collect();
        nodes.push(json!({"id": format!("n{:05}", n - 1), "prompt": "p", "resolution": "r"}));
        json!({"key": "long", "title": "Long", "department": "it", "start_node": "n00000", "nodes": nodes})
    };
    let (status, value) = w.call("POST", &agent, "/api/flows", chain(20_000)).await;
    assert_eq!(status, 422, "{value}");
    assert_eq!(
        w.call("POST", &agent, "/api/flows", chain(201)).await.0,
        422
    );
    assert_eq!(
        w.call("POST", &agent, "/api/flows", chain(200)).await.0,
        201
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn another_department_cannot_replace_a_runbook_or_guided_flow() {
    let w = world().await;
    let (admin, agent) = w.base().await;
    w.ok(
        "POST",
        &admin,
        "/api/departments",
        json!({"key": "fac", "name": "Facilities"}),
    )
    .await;
    let fay = w.who("fay", "acme", &["dept=fac"]);
    let runbook = |title: &str, dept: &str| {
        json!({"key": "db", "title": title, "department": dept,
            "steps": [{"key": "ok", "title": "Do", "department": dept}]})
    };
    let flow = |title: &str, dept: &str| {
        json!({"key": "vpn", "title": title, "department": dept, "start_node": "a",
            "nodes": [{"id": "a", "prompt": "p", "resolution": "r"}]})
    };
    w.ok("POST", &agent, "/api/runbooks", runbook("IT runbook", "it"))
        .await;
    w.ok("POST", &agent, "/api/flows", flow("IT flow", "it"))
        .await;

    let (status, value) = w
        .call("POST", &fay, "/api/runbooks", runbook("Mine", "fac"))
        .await;
    assert_eq!(status, 403, "{value}");
    let (status, value) = w
        .call("POST", &fay, "/api/flows", flow("Mine", "fac"))
        .await;
    assert_eq!(status, 403, "{value}");
    for path in ["/api/runbooks", "/api/flows"] {
        let listed = w.ok("GET", &agent, path, Value::Null).await;
        assert_eq!(listed["items"][0]["department"], "it", "{path}: {listed}");
    }
    // The owning department still edits its own, and an administrator may move one.
    w.ok(
        "POST",
        &agent,
        "/api/runbooks",
        runbook("IT runbook 2", "it"),
    )
    .await;
    w.ok("POST", &agent, "/api/flows", flow("IT flow 2", "it"))
        .await;
    w.ok("POST", &admin, "/api/runbooks", runbook("Moved", "fac"))
        .await;
    w.ok("POST", &admin, "/api/flows", flow("Moved", "fac"))
        .await;
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn chat_callers_are_matched_by_platform_id_and_never_by_name() {
    use hmac::{Hmac, KeyInit, Mac};
    use std::fmt::Write as _;

    // No other test in this binary reads these.
    unsafe {
        std::env::set_var("ESM_TEAMS_SIGNING_SECRET", b64(b"teams-shared-key"));
        std::env::set_var("ESM_TEAMS_TENANT", "acme");
        std::env::set_var("ESM_SLACK_SIGNING_SECRET", "slack-secret");
        std::env::set_var("ESM_SLACK_TENANT", "acme");
    }
    let w = world().await;
    let (admin, _) = w.base().await;
    w.ok(
        "POST",
        &admin,
        "/scim/v2/Users",
        json!({"userName": "vera", "displayName": "Vera Victim", "externalId": "aad-vera"}),
    )
    .await;
    w.ok(
        "POST",
        &admin,
        "/scim/v2/Users",
        json!({"userName": "sid", "externalId": "U0SID"}),
    )
    .await;

    let teams = async |subject: &str, from: Value| {
        let body = json!({"text": format!("create fault {subject}"), "from": from}).to_string();
        let mut mac = Hmac::<sha2::Sha256>::new_from_slice(b"teams-shared-key").unwrap();
        mac.update(body.as_bytes());
        let signature = b64(&mac.finalize().into_bytes());
        let response = w
            .server
            .post("/api/channels/teams/command")
            .add_header("authorization", format!("HMAC {signature}"))
            .text(body)
            .await;
        assert_eq!(response.status_code(), 200, "{}", response.text());
    };
    let slack = async |subject: &str, user_id: &str, user_name: &str| {
        let body = format!("text=create+fault+{subject}&user_id={user_id}&user_name={user_name}");
        let now = jiff::Timestamp::now().as_second().to_string();
        let mut mac = Hmac::<sha2::Sha256>::new_from_slice(b"slack-secret").unwrap();
        mac.update(format!("v0:{now}:{body}").as_bytes());
        let signature: String =
            mac.finalize()
                .into_bytes()
                .iter()
                .fold(String::new(), |mut hex, byte| {
                    write!(hex, "{byte:02x}").unwrap();
                    hex
                });
        let response = w
            .server
            .post("/api/channels/slack/command")
            .add_header("x-slack-request-timestamp", now)
            .add_header("x-slack-signature", format!("v0={signature}"))
            .text(body)
            .await;
        assert_eq!(response.status_code(), 200, "{}", response.text());
    };
    teams(
        "ByDisplayName",
        json!({"id": "29:mallory", "name": "Vera Victim"}),
    )
    .await;
    teams("ByUserName", json!({"id": "29:mallory", "name": "vera"})).await;
    teams(
        "ByObjectId",
        json!({"id": "29:vera", "aadObjectId": "aad-vera", "name": "V"}),
    )
    .await;
    slack("SlackByName", "U0MALLORY", "vera").await;
    slack("SlackById", "U0SID", "anything").await;

    for (subject, expected) in [
        ("ByDisplayName", "teams:29:mallory"),
        ("ByUserName", "teams:29:mallory"),
        ("ByObjectId", "vera"),
        ("SlackByName", "slack:U0MALLORY"),
        ("SlackById", "sid"),
    ] {
        let mut tx = enterprise_service_management::db::begin(&w.database.pool, "acme")
            .await
            .unwrap();
        let requester: String =
            sqlx::query_scalar("SELECT requester FROM cases WHERE subject = $1")
                .bind(subject)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(requester, expected, "{subject}");
    }
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_department_restricted_later_hides_its_past_audit_entries_and_their_hashes() {
    let w = world().await;
    let (boss, agent) = w.base().await;
    w.ok(
        "POST",
        &boss,
        "/api/departments",
        json!({"key": "law", "name": "Law"}),
    )
    .await;
    w.ok(
        "POST",
        &boss,
        "/api/catalogue",
        json!({"key": "claim", "name": "Claim", "department": "law"}),
    )
    .await;
    let rita = w.who("rita", "acme", &[]);
    let secret = w.raise(&rita, "claim").await;
    w.raise(&agent, "fault").await;
    let olive = w.who("olive", "acme", &["access=admin"]);
    // Done in the database: what matters here is that the entries were written before.
    let mut tx = enterprise_service_management::db::begin(&w.database.pool, "acme")
        .await
        .unwrap();
    sqlx::query("UPDATE departments SET restricted = true WHERE key = 'law'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let log = w.ok("GET", &olive, "/api/audit", Value::Null).await;
    let entries = log.as_array().unwrap();
    let at = entries
        .iter()
        .position(|e| e["subject"] == secret.as_str())
        .unwrap();
    assert_eq!(entries[at]["actor"], "[restricted]", "{log}");
    // Its hash, and any computed from it, would let the name be guessed and checked.
    for entry in &entries[at..] {
        assert!(entry["hash"].is_null(), "{entry}");
    }
    assert!(entries[at - 1]["hash"].is_string());
    assert!(entries[at + 1]["prev_hash"].is_null());
    let anchor = w.ok("GET", &olive, "/api/audit/anchor", Value::Null).await;
    assert!(anchor["tail_hash"].is_null(), "{anchor}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn the_audit_log_does_not_name_who_worked_a_restricted_case() {
    let w = world().await;
    let (boss, agent) = w.base().await;
    let (hr_admin, hr) = w.restricted_hr().await;
    let rita = w.who("rita", "acme", &[]);
    let secret = w.raise(&rita, "query").await;
    let open = w.raise(&agent, "fault").await;
    let case = format!("/api/cases/{secret}");
    w.ok("PATCH", &hr, &case, json!({"status": "in_progress"}))
        .await;
    let file = w
        .ok(
            "POST",
            &hr,
            &format!("{case}/attachments"),
            text_file(b"file"),
        )
        .await;
    let file = file["id"].as_str().unwrap().to_owned();
    w.ok(
        "DELETE",
        &hr_admin,
        &format!("/api/attachments/{file}"),
        Value::Null,
    )
    .await;
    w.ok("PATCH", &hr, &case, json!({"status": "resolved"}))
        .await;
    let draft = w
        .ok(
            "POST",
            &hr,
            &format!("{case}/draft-article"),
            json!({"body": "How"}),
        )
        .await;
    let draft = draft["id"].as_str().unwrap().to_owned();
    w.ok("PATCH", &hr, &case, json!({"status": "closed"})).await;

    let about = |log: &Value, id: &str| -> Vec<Value> {
        log.as_array()
            .unwrap()
            .iter()
            .filter(|e| e["subject"] == id || e["detail"]["case_id"] == id)
            .cloned()
            .collect()
    };
    let check = async || {
        let log = w.ok("GET", &boss, "/api/audit", Value::Null).await;
        for id in [&secret, &file, &draft] {
            let entries = about(&log, id);
            assert!(!entries.is_empty(), "{id}: {log}");
            for entry in entries {
                assert_eq!(entry["actor"], "[restricted]", "{entry}");
                assert_eq!(entry["detail"], json!({"redacted": true}), "{entry}");
            }
        }
        let text = log.to_string();
        for name in ["rita", "henry"] {
            assert!(!text.contains(name), "{name}: {text}");
        }
        // Everything else is as it was, and the chain still verifies.
        assert_eq!(about(&log, &open)[0]["actor"], "ian");
        let verified = w.ok("GET", &boss, "/api/audit/verify", Value::Null).await;
        assert_eq!(verified["intact"], true);
    };
    check().await;
    // A member of the department reads it all.
    let full = w.ok("GET", &hr_admin, "/api/audit", Value::Null).await;
    assert_eq!(about(&full, &secret)[0]["actor"], "rita", "{full}");
    assert!(full.to_string().contains("henry"));

    // Erasure removes the case, not the secret of who worked it.
    let number = w
        .read::<i64>("acme", "SELECT max(number) - 1 FROM cases")
        .await;
    w.ok(
        "POST",
        &hr_admin,
        &format!("{case}/erase"),
        json!({"number": number}),
    )
    .await;
    check().await;
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_subject_export_does_not_count_the_cases_it_may_not_show() {
    let w = world().await;
    let (boss, agent) = w.base().await;
    let (hr_admin, _) = w.restricted_hr().await;
    let rita = w.who("rita", "acme", &[]);
    let ravi = w.who("ravi", "acme", &[]);
    for _ in 0..3 {
        w.raise(&rita, "query").await;
    }
    w.raise(&rita, "fault").await;
    w.raise(&ravi, "fault").await;
    let _ = agent;
    let export = async |who: &str, subject: &str| {
        w.ok(
            "GET",
            who,
            &format!("/api/compliance/dsar/{subject}"),
            Value::Null,
        )
        .await
    };
    let hers = export(&boss, "rita").await;
    let his = export(&boss, "ravi").await;
    // What differs between a person with restricted cases and one without is nothing.
    for got in [&hers, &his] {
        assert_eq!(got["cases"].as_array().unwrap().len(), 1, "{got}");
        assert_eq!(got["audit_events_count"], 1, "{got}");
        assert_eq!(
            got["restricted_departments_omitted"],
            json!(["hr"]),
            "{got}"
        );
        assert!(got.get("omitted_restricted_cases").is_none(), "{got}");
    }
    let full = export(&hr_admin, "rita").await;
    assert_eq!(full["cases"].as_array().unwrap().len(), 4);
    assert_eq!(full["audit_events_count"], 4);
    assert_eq!(full["restricted_departments_omitted"], json!([]));
    let log = w
        .ok("GET", &boss, "/api/audit", Value::Null)
        .await
        .to_string();
    assert!(!log.contains("omitted_restricted_cases"), "{log}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_legal_hold_keeps_the_files_of_a_case() {
    let w = world().await;
    let (admin, agent) = w.base().await;
    let id = w.raise(&agent, "fault").await;
    let file = w
        .ok(
            "POST",
            &agent,
            &format!("/api/cases/{id}/attachments"),
            text_file(b"evidence"),
        )
        .await;
    let file = format!("/api/attachments/{}", file["id"].as_str().unwrap());
    let hold = format!("/api/cases/{id}/legal-hold");
    w.ok("PUT", &admin, &hold, json!({"legal_hold": true}))
        .await;

    let (status, value) = w.call("DELETE", &admin, &file, Value::Null).await;
    assert_eq!(status, 422, "{value}");
    assert_eq!(
        w.server
            .get(&file)
            .add_header("authorization", &admin)
            .await
            .status_code(),
        200
    );

    w.ok("PUT", &admin, &hold, json!({"legal_hold": false}))
        .await;
    assert_eq!(w.call("DELETE", &admin, &file, Value::Null).await.0, 204);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn only_an_owning_department_administrator_deletes_a_case_file() {
    let w = world().await;
    let (admin, agent) = w.base().await;
    let id = w.raise(&agent, "fault").await;
    // An administrator of no department, uploading to their own request.
    let outsider = w.who("olive", "acme", &["access=admin"]);
    let own = w.raise(&outsider, "fault").await;
    for (who, case) in [(&agent, &id), (&outsider, &own)] {
        let file = w
            .ok(
                "POST",
                who,
                &format!("/api/cases/{case}/attachments"),
                text_file(b"mine"),
            )
            .await;
        let file = format!("/api/attachments/{}", file["id"].as_str().unwrap());
        assert_eq!(w.call("DELETE", who, &file, Value::Null).await.0, 403);
        assert_eq!(w.call("DELETE", &admin, &file, Value::Null).await.0, 204);
    }
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_deactivated_person_is_refused_by_the_provider_object_id() {
    use enterprise_service_management::{auth::Auth, oidc};
    const ISSUER: &str = "https://id.example.org/realm";
    // A throwaway key, published in this file.
    const KEY: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgm6upgKprEdospMx5
FUMtF2vxdlsV3cFGfnn+fNvCoP2hRANCAARifB4LKgA87OiIXxmUbZhJz7YuCcCm
Gc/gtIhTyl+CZJRNvIA6LLb3PfKHFbXDtr3foVOqWsbuncgcMXm+/vd7
-----END PRIVATE KEY-----
";
    let w = world().await;
    let (admin, _) = w.base().await;
    let settings = oidc::OidcSettings::from_lookup("ESM", |name| match name {
        "ESM_OIDC_ISSUER" => Some(ISSUER.into()),
        "ESM_OIDC_AUDIENCES" => Some("esm".into()),
        "ESM_OIDC_ROLE_MAP" => {
            Some(r#"{"staff": {"tenant": ["acme"], "access": ["write"]}}"#.into())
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
    let ctx = context(Environment::Test, &w.database, &[]);
    let server = TestServer::new(app::router(&ctx, auth).unwrap());
    // As Microsoft Entra ID sends them: the subject is particular to this application, and
    // only the object id is what SCIM knows as `externalId`.
    let token = {
        let now = jiff::Timestamp::now().as_second();
        let mut header = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::ES256);
        header.kid = Some("k1".into());
        let claims = json!({"iss": ISSUER, "aud": "esm", "iat": now, "exp": now + 300,
            "sub": "pairwise-7", "oid": "object-7", "email": "alias@example.org",
            "email_verified": true, "roles": ["staff"]});
        let key = jsonwebtoken::EncodingKey::from_ec_pem(KEY.as_bytes()).unwrap();
        format!(
            "Bearer {}",
            jsonwebtoken::encode(&header, &claims, &key).unwrap()
        )
    };
    assert_eq!(
        call(&server, "GET", &token, "/api/me", Value::Null).await.0,
        200
    );
    w.ok(
        "POST",
        &admin,
        "/scim/v2/Users",
        json!({"userName": "sam@corp.example", "externalId": "object-7", "active": false}),
    )
    .await;
    let (status, value) = call(&server, "GET", &token, "/api/me", Value::Null).await;
    assert_eq!(status, 403, "{value}");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_change_window_counts_the_restricted_overlaps_it_will_not_name() {
    let w = world().await;
    let (admin, agent) = w.base().await;
    let (hr_admin, hr) = w.restricted_hr().await;
    w.ok(
        "POST",
        &hr_admin,
        "/api/catalogue",
        json!({"key": "hr-change", "name": "HR change", "department": "hr", "kind": "change"}),
    )
    .await;
    w.ok(
        "POST",
        &admin,
        "/api/catalogue",
        json!({"key": "it-change", "name": "IT change", "department": "it", "kind": "change"}),
    )
    .await;
    w.ok(
        "POST",
        &admin,
        "/api/assets",
        json!({"tag": "DB-1", "name": "Db", "kind": "db"}),
    )
    .await;
    let window = json!({"change_type": "normal",
        "planned_start": "2027-06-11T02:00:00Z", "planned_end": "2027-06-11T04:00:00Z"});
    let secret = w.raise(&hr, "hr-change").await;
    let open = w.raise(&agent, "it-change").await;
    let mine = w.raise(&agent, "it-change").await;
    for (who, case) in [(&hr, &secret), (&agent, &open), (&agent, &mine)] {
        w.ok(
            "POST",
            who,
            &format!("/api/cases/{case}/assets"),
            json!({"tag": "DB-1"}),
        )
        .await;
    }
    for (who, case) in [(&hr, &secret), (&agent, &open)] {
        w.ok(
            "PUT",
            who,
            &format!("/api/cases/{case}/schedule"),
            window.clone(),
        )
        .await;
    }
    let got = w
        .ok(
            "PUT",
            &agent,
            &format!("/api/cases/{mine}/schedule"),
            window,
        )
        .await;
    let shown = &got["conflicts"]["asset_overlaps"];
    assert_eq!(shown.as_array().unwrap().len(), 1, "{got}");
    assert_eq!(shown[0]["case_id"], open);
    assert_eq!(got["conflicts"]["hidden_asset_overlaps"], 1, "{got}");
    assert!(!got.to_string().contains(&secret), "{got}");
    w.database.close().await;
}

/// Tests that set `ESM_OCR_URL` take turns.
static OCR: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A stand-in OCR sidecar on loopback that reads every file as the same invoice.
async fn ocr_sidecar() -> String {
    let app = axum::Router::new().route(
        "/ocr",
        axum::routing::post(|| async {
            axum::Json(json!({"text": "Invoice No: INV-OCR-1\nTotal due: GBP 9.00"}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/ocr", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

fn upload(content_type: &str, bytes: &[u8]) -> Value {
    json!({"filename": "scan", "content_type": content_type, "data_base64": b64(bytes)})
}

fn field<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value["fields"]
        .as_array()?
        .iter()
        .find(|f| f["field"] == name)?["value"]
        .as_str()
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn the_configured_ocr_sidecar_alone_may_be_private_and_plain_http() {
    let _turn = OCR.lock().await;
    let w = world().await;
    let (_, agent) = w.base().await;
    let sidecar = ocr_sidecar().await;
    let image = upload("image/png", b"\x89PNG\r\n\x1a\nscan");
    let path = "/api/documents/extract/upload";
    unsafe { std::env::set_var("ESM_OCR_URL", &sidecar) };
    let (status, value) = w.call("POST", &agent, path, image.clone()).await;
    assert_eq!(status, 200, "{value}");
    assert_eq!(field(&value, "invoice_number"), Some("INV-OCR-1"));

    // In production, a document does not cross a public network in plain text.
    let production = context(Environment::Production, &w.database, &[]);
    let verifier = w.keys.verifier("authentication-service", "main-x-service");
    let server = TestServer::new(app::router(&production, verifier).unwrap());
    // Nothing answers at this address.
    unsafe { std::env::set_var("ESM_OCR_URL", "http://192.0.1.1:9/ocr") };
    let (status, value) = call(&server, "POST", &agent, path, image.clone()).await;
    assert_eq!(
        (status, value["code"].as_str()),
        (502, Some("ocr_insecure")),
        "{value}"
    );
    // A private sidecar is still reached.
    unsafe { std::env::set_var("ESM_OCR_URL", &sidecar) };
    assert_eq!(call(&server, "POST", &agent, path, image).await.0, 200);
    unsafe { std::env::remove_var("ESM_OCR_URL") };
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn import_applies_changes_to_an_existing_department() {
    let w = world().await;
    let (boss, _) = w.base().await;
    let olive = w.who("olive", "acme", &["access=admin"]);
    let bundle = |name: &str, restricted: bool| {
        json!({"bundle": {"schema_version": 1,
            "departments": [{"key": "it", "name": name, "restricted": restricted}]}})
    };
    let path = "/api/config/import";
    let done = w.ok("POST", &olive, path, bundle("IT secure", true)).await;
    assert_eq!(done["summary"]["departments"], 1);
    let name: String = w
        .read(
            "acme",
            "SELECT name || ':' || restricted FROM departments WHERE key = 'it'",
        )
        .await;
    assert_eq!(name, "IT secure:true");
    let again = w.ok("POST", &olive, path, bundle("IT secure", true)).await;
    assert_eq!(
        again["summary"]["departments"], 0,
        "nothing changed: {again}"
    );

    // Lifting a restriction would show the department's cases to the importer.
    let (status, value) = w
        .call("POST", &olive, path, bundle("IT secure", false))
        .await;
    assert_eq!(status, 422, "{value}");
    w.ok("POST", &boss, path, bundle("IT", false)).await;
    let name: String = w
        .read(
            "acme",
            "SELECT name || ':' || restricted FROM departments WHERE key = 'it'",
        )
        .await;
    assert_eq!(name, "IT:false");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn import_checks_what_the_ordinary_routes_check_and_previews_a_new_tenant() {
    let w = world().await;
    let fresh = w.who("nia", "fresh", &["access=admin"]);
    let path = "/api/config/import";
    let it = json!({"key": "it", "name": "IT"});
    let preview = w
        .ok(
            "POST",
            &fresh,
            path,
            json!({"dry_run": true, "bundle": {"schema_version": 1, "departments": [it]}}),
        )
        .await;
    assert_eq!(preview["summary"]["departments"], 1);
    let tenants: i64 = sqlx::query_scalar("SELECT count(*) FROM tenants WHERE id = 'fresh'")
        .fetch_one(&w.database.pool)
        .await
        .unwrap();
    assert_eq!(tenants, 0, "a preview keeps nothing");

    let step = json!({"key": "do", "title": "Do", "department": "nobody"});
    for bad in [
        json!({"catalogue": [{"key": "c", "name": "C", "department": "it", "workflow_key": "missing"}]}),
        json!({"catalogue": [{"key": "c", "name": "C", "department": "it", "priority": "enormous"}]}),
        json!({"catalogue": [{"key": "c", "name": "C", "department": "it", "kind": "wish"}]}),
        json!({"catalogue": [{"key": "c", "name": "C", "department": "it", "routing": {"a": 1}}]}),
        json!({"flows": [{"key": "f", "title": "F", "department": "it", "start_node": "nowhere",
            "nodes": [{"id": "a", "prompt": "p", "resolution": "r"}]}]}),
        json!({"flows": [{"key": "f", "title": "F", "department": "it", "start_node": "a",
            "nodes": {"a": "garbage"}}]}),
        json!({"runbooks": [{"key": "r", "title": "R", "department": "it", "steps": [step]}]}),
        json!({"workflows": [{"key": "w", "name": "W", "steps": [step]}]}),
        json!({"default_sla_policies": [{"priority": "normal", "response_minutes": 1, "resolve_minutes": 1,
            "calendar": {"time_zone": "Mars/Base", "start_hour": 9, "end_hour": 17}}]}),
        json!({"languages": {"primary_language": "English please"}}),
    ] {
        let mut bundle = bad.clone();
        bundle["schema_version"] = json!(1);
        bundle["departments"] = json!([it]);
        let (status, value) = w
            .call("POST", &fresh, path, json!({"bundle": bundle}))
            .await;
        assert_eq!(status, 422, "{bad}: {value}");
    }
    let departments = w.ok("GET", &fresh, "/api/departments", Value::Null).await;
    assert_eq!(departments, json!([]), "a refused bundle applies nothing");

    // A workflow in the same bundle satisfies the catalogue item that names it.
    w.ok(
        "POST",
        &fresh,
        path,
        json!({"bundle": {"schema_version": 1, "departments": [it],
            "workflows": [{"key": "w", "name": "W", "steps": [{"key": "do", "title": "Do", "department": "it"}]}],
            "catalogue": [{"key": "c", "name": "C", "department": "it", "workflow_key": "w"}]}}),
    )
    .await;
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn production_refuses_to_store_a_secret_without_a_key() {
    // ESM_SECRET_KEY is set by no test in this binary.
    let w = world_in(Environment::Production).await;
    let (admin, _) = w.base().await;
    let hook = json!({"url": "https://hooks.example.org/esm", "events": ["case.created"]});
    let (status, value) = w.call("POST", &admin, "/api/webhooks", hook).await;
    assert_eq!(status, 422, "{value}");
    assert!(value.to_string().contains("ESM_SECRET_KEY"), "{value}");
    let policy = json!({"enabled": false, "api_key": "sk-test-only"});
    assert_eq!(w.call("PUT", &admin, "/api/ai/policy", policy).await.0, 422);
    let stored: i64 = w.read("acme", "SELECT count(*) FROM webhooks").await;
    assert_eq!(stored, 0);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn the_signed_public_endpoints_are_rate_limited() {
    let w = world().await;
    let mut limited = None;
    for _ in 0..700 {
        let response = w
            .server
            .post("/api/channels/teams/command")
            .text("{}")
            .await;
        if response.status_code() == 429 {
            limited = Some(response);
            break;
        }
    }
    let response = limited.expect("no refusal in 700 unsigned requests");
    assert!(
        response
            .header("retry-after")
            .to_str()
            .unwrap()
            .parse::<u32>()
            .unwrap()
            >= 1
    );
    // Routes behind a bearer token have their own allowances.
    let admin = w.who("boss", "acme", &["access=admin"]);
    assert_eq!(w.call("GET", &admin, "/api/me", Value::Null).await.0, 200);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_starter_pack_sets_up_a_new_tenant_with_a_target_for_every_item() {
    let w = world().await;
    let admin = w.who("nia", "fresh", &["access=admin"]);
    for pack in ["it", "hr", "facilities", "finance", "legal"] {
        let (status, value) = w
            .call(
                "POST",
                &admin,
                &format!("/api/starter-packs/{pack}/apply"),
                json!({}),
            )
            .await;
        assert_eq!(status, 200, "{pack}: {value}");
    }
    let untargeted: i64 = w
        .read(
            "fresh",
            "SELECT count(*) FROM catalogue_items c WHERE NOT EXISTS (SELECT 1 FROM sla_policies p \
               WHERE p.department_id = c.department_id AND p.priority = c.priority)",
        )
        .await;
    assert_eq!(untargeted, 0);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_null_clears_a_review_date_and_a_translation() {
    let w = world().await;
    let (_, agent) = w.base().await;
    let made = w
        .ok(
            "POST",
            &agent,
            "/api/knowledge",
            json!({"title": "T", "body": "B", "department": "it", "review_due_at": "2027-01-01",
                "secondary_title": "Teitl", "secondary_body": "Corff"}),
        )
        .await;
    let path = format!("/api/knowledge/{}", made["id"].as_str().unwrap());
    let base = json!({"title": "T", "body": "B", "department": "it"});
    let read = async || w.ok("GET", &agent, "/api/knowledge", Value::Null).await[0].clone();

    // Leaving a field out keeps it.
    w.ok("PUT", &agent, &path, base.clone()).await;
    assert_eq!(read().await["review_due_at"], "2027-01-01");
    assert_eq!(read().await["secondary_title"], "Teitl");

    let mut clear = base;
    for key in ["review_due_at", "secondary_title", "secondary_body"] {
        clear[key] = Value::Null;
    }
    w.ok("PUT", &agent, &path, clear).await;
    let after = read().await;
    for key in ["review_due_at", "secondary_title", "secondary_body"] {
        assert!(after[key].is_null(), "{key}: {after}");
    }
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_file_no_scanner_has_seen_is_recorded_as_unscanned() {
    let w = world().await;
    let (_, agent) = w.base().await;
    let id = w.raise(&agent, "fault").await;
    let path = format!("/api/cases/{id}/attachments");
    let file = w.ok("POST", &agent, &path, text_file(b"hello")).await;
    assert_eq!(file["scan_status"], "unscanned");
    let listed = w.ok("GET", &agent, &path, Value::Null).await;
    assert_eq!(listed["items"][0]["scan_status"], "unscanned");
    let audited: String = w
        .read(
            "acme",
            "SELECT detail->>'scan_status' FROM audit_log WHERE action = 'attachment.added'",
        )
        .await;
    assert_eq!(audited, "unscanned");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn fields_are_read_from_a_compressed_pdf_and_a_stamped_scan_goes_to_ocr() {
    let _turn = OCR.lock().await;
    let w = world().await;
    let (_, agent) = w.base().await;
    let path = "/api/documents/extract/upload";
    unsafe { std::env::remove_var("ESM_OCR_URL") };
    let invoice = include_bytes!("fixtures/compressed-invoice.pdf");
    let value = w
        .ok("POST", &agent, path, upload("application/pdf", invoice))
        .await;
    assert_eq!(value["source"], "pdf");
    assert_eq!(field(&value, "invoice_number"), Some("INV-5521"), "{value}");
    assert_eq!(field(&value, "total"), Some("GBP 150.00"), "{value}");

    // A scan whose only text is a stamp has no fields of its own, so it goes to the sidecar.
    unsafe { std::env::set_var("ESM_OCR_URL", ocr_sidecar().await) };
    let stamped = include_bytes!("fixtures/stamp-only.pdf");
    let value = w
        .ok("POST", &agent, path, upload("application/pdf", stamped))
        .await;
    assert_eq!(value["source"], "ocr", "{value}");
    assert_eq!(field(&value, "invoice_number"), Some("INV-OCR-1"));
    unsafe { std::env::remove_var("ESM_OCR_URL") };
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn scim_updates_keep_people_in_sync() {
    const ENTERPRISE: &str = "urn:ietf:params:scim:schemas:extension:enterprise:2.0:User";
    let w = world().await;
    let (admin, _) = w.base().await;
    let mut new = json!({"userName": "sam@example.org", "externalId": "object-7", "displayName": "Sam",
        "emails": [{"value": "sam@example.org", "type": "work", "primary": true}]});
    new[ENTERPRISE] = json!({"department": "hr", "manager": {"value": "boss-1"}});
    let made = w.ok("POST", &admin, "/scim/v2/Users", new).await;
    assert_eq!(made["department"], "hr", "{made}");
    assert_eq!(made["manager"], "boss-1", "{made}");
    let path = format!("/scim/v2/Users/{}", made["id"].as_str().unwrap());

    // As Microsoft Entra ID sends a move.
    let moved = w
        .ok(
            "PATCH",
            &admin,
            &path,
            json!({"schemas": ["urn:ietf:params:scim:api:messages:2.0:PatchOp"], "Operations": [
                {"op": "Replace", "path": format!("{ENTERPRISE}:department"), "value": "it"},
                {"op": "Add", "path": format!("{ENTERPRISE}:manager"), "value": "boss-2"},
                {"op": "Replace", "path": "emails[type eq \"work\"].value", "value": "s.new@example.org"},
                {"op": "Replace", "path": "displayName", "value": "Sam New"},
                {"op": "Replace", "path": "name.givenName", "value": "Sam"},
            ]}),
        )
        .await;
    assert_eq!(moved["department"], "it", "{moved}");
    assert_eq!(moved["manager"], "boss-2", "{moved}");
    assert_eq!(moved["emails"][0]["value"], "s.new@example.org", "{moved}");
    assert_eq!(moved["displayName"], "Sam New", "{moved}");
    assert_eq!(moved["active"], true);
    // Without a path, the value holds the attributes.
    let removed = w
        .ok(
            "PATCH",
            &admin,
            &path,
            json!({"Operations": [
                {"op": "replace", "value": {"active": "False", "location": "Cardiff"}},
                {"op": "remove", "path": format!("{ENTERPRISE}:manager")},
            ]}),
        )
        .await;
    assert_eq!(removed["active"], false, "{removed}");
    assert_eq!(removed["location"], "Cardiff");
    assert!(removed["manager"].is_null(), "{removed}");

    // PUT replaces the resource: what it leaves out is cleared.
    let put = w
        .ok(
            "PUT",
            &admin,
            &path,
            json!({"userName": "sam@example.org", "externalId": "object-7", "active": true}),
        )
        .await;
    assert!(
        put["department"].is_null() && put["location"].is_null(),
        "{put}"
    );
    assert_eq!(put["active"], true);

    // Totals are totals, and the list is read in pages.
    for name in ["ann", "bea"] {
        w.ok("POST", &admin, "/scim/v2/Users", json!({"userName": name}))
            .await;
    }
    let page = w
        .ok(
            "GET",
            &admin,
            "/scim/v2/Users?startIndex=2&count=1",
            Value::Null,
        )
        .await;
    assert_eq!(page["totalResults"], 3, "{page}");
    assert_eq!(page["startIndex"], 2);
    assert_eq!(page["itemsPerPage"], 1);
    assert_eq!(page["Resources"][0]["userName"], "bea");
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn asset_sync_keeps_what_the_source_leaves_out() {
    let w = world().await;
    let (admin, _) = w.base().await;
    let sync = async |asset: Value| {
        w.ok(
            "POST",
            &admin,
            "/api/assets/sync",
            json!({"source": "mdm", "assets": [asset]}),
        )
        .await;
        w.ok("GET", &admin, "/api/assets", Value::Null).await[0].clone()
    };
    let fields = [
        "owner",
        "site",
        "building",
        "maintenance_window",
        "access_clearance",
    ];
    let mut full = json!({"tag": "L-1", "name": "Laptop", "kind": "laptop"});
    for field in fields {
        full[field] = json!("kept");
    }
    sync(full).await;
    let after = sync(json!({"tag": "L-1", "name": "Laptop 2", "kind": "laptop"})).await;
    for field in fields {
        assert_eq!(after[field], "kept", "{after}");
    }
    let mut blank = json!({"tag": "L-1", "name": "Laptop 2", "kind": "laptop"});
    for field in fields {
        blank[field] = json!("");
    }
    let after = sync(blank).await;
    for field in fields {
        assert!(
            after[field].is_null(),
            "an empty value clears {field}: {after}"
        );
    }
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn hand_off_time_starts_when_the_step_is_ready() {
    let w = world().await;
    let (admin, agent) = w.base().await;
    w.ok(
        "POST",
        &admin,
        "/api/departments",
        json!({"key": "fac", "name": "Facilities"}),
    )
    .await;
    let fay = w.who("fay", "acme", &["dept=fac"]);
    w.ok(
        "POST",
        &admin,
        "/api/workflows",
        json!({"key": "two", "name": "Two", "steps": [
            {"key": "first", "title": "First", "department": "it"},
            {"key": "second", "title": "Second", "department": "fac", "depends_on": ["first"]}]}),
    )
    .await;
    w.ok(
        "POST",
        &admin,
        "/api/catalogue",
        json!({"key": "job", "name": "Job", "department": "it", "workflow_key": "two"}),
    )
    .await;
    let id = w.raise(&agent, "job").await;
    // The case, and so the first step, is ten hours old.
    let mut tx = enterprise_service_management::db::begin(&w.database.pool, "acme")
        .await
        .unwrap();
    sqlx::query("UPDATE cases SET created_at = now() - interval '10 hours'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for (who, step) in [(&agent, "first"), (&fay, "second")] {
        w.ok(
            "POST",
            who,
            &format!("/api/cases/{id}/tasks/{step}"),
            json!({"decision": "done"}),
        )
        .await;
    }
    let trends = w
        .ok("GET", &admin, "/api/analytics/trends", Value::Null)
        .await;
    let seconds = |department: &str| {
        trends["handoffs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["department"] == department)
            .unwrap()["median_seconds"]
            .as_i64()
            .unwrap()
    };
    assert!(
        seconds("fac") < 600,
        "the second step is charged for the first: {trends}"
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn trends_count_resolutions_and_breaches_when_they_happen() {
    let w = world().await;
    let (_, agent) = w.base().await;
    let id = w.raise(&agent, "fault").await;
    let case = format!("/api/cases/{id}");
    w.ok("PATCH", &agent, &case, json!({"status": "in_progress"}))
        .await;
    w.ok("PATCH", &agent, &case, json!({"status": "resolved"}))
        .await;
    let mut tx = enterprise_service_management::db::begin(&w.database.pool, "acme")
        .await
        .unwrap();
    sqlx::query("UPDATE cases SET created_at = now() - interval '60 days'")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO escalations (case_id, target, level) SELECT id, 'resolve', 'breach' FROM cases",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let trends = w
        .ok(
            "GET",
            &agent,
            "/api/analytics/trends?days=30&bucket=day",
            Value::Null,
        )
        .await;
    let today = jiff::Timestamp::now().to_string()[..10].to_owned();
    assert_eq!(
        trends["series"],
        json!([{"period": today, "opened": 0, "resolved": 1, "breached": 1}]),
        "{trends}"
    );
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn the_upload_limit_is_stated_as_it_is() {
    let w = world().await;
    let (_, agent) = w.base().await;
    let id = w.raise(&agent, "fault").await;
    let path = format!("/api/cases/{id}/attachments");
    w.ok("POST", &agent, &path, text_file(&vec![b'a'; 1_499_000]))
        .await;
    let too_long = vec![b'a'; 1_499_001];
    for path in [path.as_str(), "/api/documents/extract/upload"] {
        let (status, value) = w.call("POST", &agent, path, text_file(&too_long)).await;
        assert_eq!(status, 422, "{value}");
        let said = value.to_string();
        assert!(
            said.contains("1,499,000 bytes") && !said.contains("MiB"),
            "{said}"
        );
    }
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn configuration_promotion_carries_the_retention_period() {
    let w = world().await;
    let (boss, _) = w.base().await;
    w.ok(
        "PUT",
        &boss,
        "/api/retention",
        json!({"department": "it", "retention_days": 90}),
    )
    .await;
    let exported = w.ok("GET", &boss, "/api/config/export", Value::Null).await;
    assert_eq!(
        exported["departments"][0]["retention_days"], 90,
        "{exported}"
    );

    let import = |days: i64| {
        json!({"bundle": {"schema_version": 1,
            "departments": [{"key": "it", "name": "IT", "retention_days": days}]}})
    };
    let path = "/api/config/import";
    // As on the retention route, only a member of the department changes what is erased.
    let olive = w.who("olive", "acme", &["access=admin"]);
    w.ok("POST", &olive, path, import(90)).await;
    assert_eq!(w.call("POST", &olive, path, import(1)).await.0, 422);
    assert_eq!(w.call("POST", &boss, path, import(99_999)).await.0, 422);
    let done = w.ok("POST", &boss, path, import(30)).await;
    assert_eq!(done["summary"]["departments"], 1);
    let days: i32 = w
        .read("acme", "SELECT retention_days FROM departments")
        .await;
    assert_eq!(days, 30);
    // A bundle that does not say leaves the period alone.
    w.ok(
        "POST",
        &boss,
        path,
        json!({"bundle": {"schema_version": 1, "departments": [{"key": "it", "name": "IT"}]}}),
    )
    .await;
    let days: i32 = w
        .read("acme", "SELECT retention_days FROM departments")
        .await;
    assert_eq!(days, 30);
    w.database.close().await;
}

#[tokio::test]
#[ignore = "needs AXA_TEST_DB_URL"]
async fn a_tenant_with_nothing_configured_exports_an_empty_bundle() {
    let w = world().await;
    let admin = w.who("boss", "new", &["access=admin"]);
    let exported = w.ok("GET", &admin, "/api/config/export", Value::Null).await;
    assert_eq!(exported["departments"], json!([]));
    assert_eq!(exported["languages"]["primary_language"], "en");
}
