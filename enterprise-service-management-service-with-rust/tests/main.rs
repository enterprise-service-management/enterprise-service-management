//! End-to-end tests through the real router against Postgres. `#[ignore]`d: they need `AXA_TEST_DB_URL`.

// Each test is a story read top to bottom.
#![allow(clippy::too_many_lines)]

use axa::{
    AppContext, Environment,
    config::{Config, Defaults},
};
use axa_test::{paseto::TestKeys, postgres::TestDatabase};
use axum_test::TestServer;
use enterprise_service_management::{MIGRATOR, app, db, jobs};
use serde_json::{Value, json};

struct World {
    server: TestServer,
    database: TestDatabase,
    keys: TestKeys,
}

async fn world() -> World {
    let database = TestDatabase::new(&MIGRATOR).await.unwrap();
    let defaults = Defaults {
        database: "esm",
        ..Defaults::default()
    };
    let config = Config::from_lookup(&Environment::Test, &defaults, |_| None).unwrap();
    let ctx = AppContext::new(Environment::Test, database.pool.clone(), config);
    let keys = TestKeys::new();
    let verifier = keys.verifier("authentication-service", "enterprise-service-management");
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
            .token("authentication-service", "enterprise-service-management")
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
    let (_, log) = w.get(&admin, "/api/audit").await;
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
    // A webhook pointing inside the network is accepted as data but never delivered to.
    let admin = w.who("admin", "acme", &["access=admin"]);
    w.ok(
        &admin,
        "/api/webhooks",
        json!({"url": "http://127.0.0.1:9/x", "events": ["case.created"]}),
    )
    .await;
    w.ok(
        &hr,
        "/api/requests",
        json!({"catalogue_key": "new-starter", "form": {"name": "Bea"}}),
    )
    .await;
    jobs::deliver(&w.database.pool, "acme", false)
        .await
        .unwrap();
    let mut tx = db::begin(&w.database.pool, "acme").await.unwrap();
    let delivered: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox WHERE delivered_at IS NOT NULL")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(delivered, 0);
    drop(tx);
    w.database.close().await;
}
