//! Privacy-safe agent collision presence and Server-Sent Events (SSE) stream.
//!
//! Every check passes through `cases::load` first (`404` if unseen) and returns only
//! opaque `{ actor, activity }` entries — never restricted case content.

use std::{
    convert::Infallible,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use axa::prelude::*;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_core::Stream;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Access, Caller, db, forbidden, invalid, load, parse_id};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PresenceInput {
    activity: String,
}

async fn active_others(tx: &mut db::Tx, case: Uuid, me: &str) -> Result<Vec<Value>> {
    sqlx::query("DELETE FROM case_presence WHERE case_id = $1 AND expires_at <= now()")
        .bind(case)
        .execute(&mut **tx)
        .await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('actor', actor, 'activity', activity) \
         FROM case_presence \
         WHERE case_id = $1 AND actor <> $2 AND expires_at > now() \
         ORDER BY actor",
    )
    .bind(case)
    .bind(me)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows)
}

pub(super) async fn heartbeat(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Json(input): Json<PresenceInput>,
) -> Result<Response> {
    if !matches!(input.activity.as_str(), "viewing" | "replying") {
        return invalid("activity must be viewing or replying");
    }
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (_, access) = load(&mut tx, &caller, case, false).await?;
    if access != Access::Agent {
        return forbidden("only the owning department reports presence");
    }
    sqlx::query(
        "INSERT INTO case_presence (case_id, actor, activity, expires_at) \
         VALUES ($1, $2, $3, now() + interval '45 seconds') \
         ON CONFLICT (tenant, case_id, actor) \
         DO UPDATE SET activity = EXCLUDED.activity, expires_at = EXCLUDED.expires_at",
    )
    .bind(case)
    .bind(&caller.sub)
    .bind(&input.activity)
    .execute(&mut *tx)
    .await?;
    let others = active_others(&mut tx, case, &caller.sub).await?;
    tx.commit().await?;
    format::json(json!({"others": others}))
}

pub(super) async fn read(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (_, access) = load(&mut tx, &caller, case, false).await?;
    if access != Access::Agent {
        return forbidden("only the owning department sees agent presence");
    }
    let others = active_others(&mut tx, case, &caller.sub).await?;
    tx.commit().await?;
    format::json(json!({"others": others}))
}

#[derive(Deserialize)]
pub(super) struct EventsQuery {
    #[serde(default)]
    once: bool,
}

/// Streams opaque presence updates for a case over Server-Sent Events (`text/event-stream`).
/// Pass `?once=true` to emit a single snapshot event and close cleanly.
pub(super) async fn events(
    State(ctx): State<AppContext>,
    caller: Caller,
    Path(case): Path<String>,
    Query(q): Query<EventsQuery>,
) -> Result<Response> {
    let case = parse_id(&case)?;
    let mut tx = db::begin(&ctx.db, &caller.tenant).await?;
    let (_, access) = load(&mut tx, &caller, case, false).await?;
    if access != Access::Agent {
        return forbidden("only the owning department may subscribe to case presence events");
    }
    let initial = active_others(&mut tx, case, &caller.sub).await?;
    tx.commit().await?;

    let (sender, receiver) = tokio::sync::mpsc::channel::<Event>(8);
    let first = Event::default()
        .event("presence")
        .data(json!({"case_id": case, "others": initial}).to_string());
    let _ = sender.try_send(first);

    if !q.once {
        let pool = ctx.db.clone();
        let tenant = caller.tenant.clone();
        let sub = caller.sub.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(5));
            tick.tick().await;
            while !sender.is_closed() {
                tick.tick().await;
                let Ok(mut tx) = db::begin(&pool, &tenant).await else {
                    break;
                };
                let Ok(others) = active_others(&mut tx, case, &sub).await else {
                    break;
                };
                let _ = tx.commit().await;
                let event = Event::default()
                    .event("presence")
                    .data(json!({"case_id": case, "others": others}).to_string());
                if sender.send(event).await.is_err() {
                    break;
                }
            }
        });
    }

    Ok(axum::response::IntoResponse::into_response(
        Sse::new(ReceiverStream(receiver))
            .keep_alive(KeepAlive::new().interval(Duration::from_secs(15))),
    ))
}

struct ReceiverStream(tokio::sync::mpsc::Receiver<Event>);

impl Stream for ReceiverStream {
    type Item = std::result::Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.0.poll_recv(cx).map(|opt| opt.map(Ok))
    }
}
