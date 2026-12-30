//! Check the checked-in contract against the very same route table used at startup.

use std::collections::BTreeSet;

use enterprise_service_management::routes;
use serde_json::{Value, json};

fn document() -> Value {
    serde_json::from_str(include_str!("../openapi.json")).unwrap()
}

fn resolve<'a>(doc: &'a Value, node: &'a Value) -> &'a Value {
    let Some(reference) = node.get("$ref") else {
        return node;
    };
    let pointer = reference
        .as_str()
        .unwrap()
        .strip_prefix('#')
        .expect("local reference");
    doc.pointer(pointer)
        .unwrap_or_else(|| panic!("dangling reference {reference}"))
}

fn check_references(doc: &Value, node: &Value) {
    match node {
        Value::Object(map) => {
            resolve(doc, node);
            for child in map.values() {
                check_references(doc, child);
            }
        }
        Value::Array(items) => {
            for item in items {
                check_references(doc, item);
            }
        }
        _ => {}
    }
}

#[test]
fn exactly_the_mounted_methods_and_paths_are_documented() {
    let doc = document();
    assert_eq!(doc["openapi"], "3.1.0");
    assert_eq!(doc["info"]["version"], env!("CARGO_PKG_VERSION"));
    check_references(&doc, &doc);

    let mounted: BTreeSet<_> = routes::table().mounted().into_iter().collect();
    let mut documented = BTreeSet::new();
    let mut names = BTreeSet::new();
    for (path, item) in doc["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            assert!(matches!(
                method.as_str(),
                "get" | "post" | "patch" | "put" | "delete"
            ));
            documented.insert((method.to_ascii_uppercase(), path.clone()));
            let name = operation["operationId"].as_str().unwrap();
            assert!(!name.is_empty() && names.insert(name), "operationId {name}");
            assert!(
                operation["summary"].as_str().is_some_and(|s| !s.is_empty()),
                "{name}"
            );
            check_parameters(&doc, path, operation);
            check_responses(&doc, operation);
        }
    }
    assert_eq!(mounted, documented);
}

fn check_parameters(doc: &Value, path: &str, operation: &Value) {
    let expected: BTreeSet<_> = path
        .split('/')
        .filter_map(|part| part.strip_prefix('{')?.strip_suffix('}'))
        .collect();
    let mut actual = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for entry in operation["parameters"].as_array().into_iter().flatten() {
        let parameter = resolve(doc, entry);
        let name = parameter["name"].as_str().unwrap();
        let location = parameter["in"].as_str().unwrap();
        assert!(
            seen.insert((name, location)),
            "duplicate {location} parameter {name} on {path}"
        );
        assert!(parameter["schema"].is_object(), "{path} {name}");
        if location == "path" {
            assert_eq!(parameter["required"], true);
            actual.insert(name);
        }
    }
    assert_eq!(expected, actual, "{path}");
}

fn check_responses(doc: &Value, operation: &Value) {
    let responses = operation["responses"].as_object().unwrap();
    assert!(responses.contains_key("default"));
    assert!(responses.keys().any(|key| key.starts_with('2')));
    for (status, entry) in responses {
        let response = resolve(doc, entry);
        assert!(response["description"].is_string());
        if status == "204" {
            assert!(response.get("content").is_none());
        } else if status.starts_with('2') {
            let content = &response["content"];
            let has_schema = content["application/json"]["schema"].is_object()
                || content["text/event-stream"]["schema"].is_object()
                || content["application/octet-stream"]["schema"].is_object();
            assert!(has_schema, "{operation}");
        }
    }
}

#[test]
fn security_and_request_formats_match_the_service() {
    let doc = document();
    let schemes = &doc["components"]["securitySchemes"];
    assert_eq!(schemes["bearerAuth"]["scheme"], "bearer");
    assert_eq!(schemes["slackSignature"]["name"], "X-Slack-Signature");
    assert_eq!(schemes["teamsSignature"]["name"], "Authorization");
    assert_eq!(
        schemes["federationSignature"]["name"],
        "X-ESM-Federation-Signature"
    );
    assert_eq!(doc["security"], json!([{"bearerAuth":[]}]));
    for (path, item) in doc["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            let security = operation.get("security").unwrap_or(&doc["security"]);
            let expected = match path.as_str() {
                "/_health/live" | "/_health/ready" | "/_health/startup" => json!([]),
                "/api/channels/slack/command" => json!([{"slackSignature":[]}]),
                "/api/channels/teams/command" => json!([{"teamsSignature":[]}]),
                "/api/federation/inbound" => json!([{"federationSignature":[]}]),
                _ => json!([{"bearerAuth":[]}]),
            };
            assert_eq!(security, &expected, "{method} {path}");
            assert_eq!(
                operation["responses"]["429"].is_object(),
                security == &doc["security"],
                "{method} {path}"
            );
            let body = operation.get("requestBody");
            if matches!(method.as_str(), "get" | "delete")
                || matches!(
                    path.as_str(),
                    "/api/channels/email/replies/claim"
                        | "/api/channels/email/replies/{id}/delivered"
                        | "/api/notifications/{id}/read"
                        | "/api/approval-cover/{id}/revoke"
                        | "/api/starter-packs/{key}/apply"
                        | "/api/schedules/run"
                        | "/api/cases/{id}/runbooks/{key}/apply"
                        | "/api/compliance/rotate-secrets"
                )
            {
                assert!(body.is_none(), "{method} {path}");
                continue;
            }
            let media = match path.as_str() {
                "/api/channels/email/raw" => "message/rfc822",
                "/api/channels/slack/command" => "application/x-www-form-urlencoded",
                _ => "application/json",
            };
            let body = body.unwrap_or_else(|| panic!("missing body on {method} {path}"));
            assert_eq!(body["required"], true);
            assert!(
                body["content"][media]["schema"].is_object(),
                "{method} {path}"
            );
        }
    }
}
