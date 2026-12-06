use std::convert::Infallible;

use axum::{
    extract::State,
    http::HeaderMap,
    response::sse::{Event, Sse},
};
use serde::Serialize;
use serde_json::json;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use super::{ApiError, Ui};
use crate::{
    error::{Error, Result},
    ops::feed::{EventsRequest, FollowItem, FollowRequest, follow_with},
};

pub(super) async fn follow(
    State(ui): State<Ui>,
    headers: HeaderMap,
) -> std::result::Result<Sse<ReceiverStream<std::result::Result<Event, Infallible>>>, ApiError> {
    let since = headers
        .get("last-event-id")
        .map(|header| {
            header
                .to_str()
                .ok()
                .and_then(|value| value.parse::<i64>().ok())
                .filter(|seq| *seq >= 0)
                .ok_or_else(|| Error::usage("Last-Event-ID must be a nonnegative event sequence"))
        })
        .transpose()?;
    let server = ui.server()?;
    let request = FollowRequest {
        events: EventsRequest {
            since,
            limit: None,
            kinds: Vec::new(),
            scope: None,
        },
        until_count: None,
        timeout_ms: Some(0),
    };
    let (send, receive) = mpsc::channel(64);
    tokio::spawn(async move {
        let stop = server.stopping.subscribe();
        let result = tokio::select! {
            biased;
            _ = send.closed() => return,
            result = follow_with(&server, request, stop, |item| {
                let event = match item {
                    FollowItem::Ready(cursor) => data(Event::default().event("ready").id(cursor.to_string()), json!({"next_since":cursor}))?,
                    FollowItem::Change(change) => data(Event::default().id(change.seq.to_string()), change)?,
                };
                Ok(send.try_send(Ok(event)).is_ok())
            }) => result,
        };
        // A slow reader can delay the terminal frame, but must not hold the store open.
        drop(server);
        let event = match result {
            Ok(done) => data(Event::default().event("done"), done),
            Err(error) => data(Event::default().event("feed-error"), json!({"error":error})),
        };
        if let Ok(event) = event {
            let _ = send.send(Ok(event)).await;
        }
    });
    Ok(Sse::new(ReceiverStream::new(receive)))
}

fn data(event: Event, value: impl Serialize) -> Result<Event> {
    event
        .json_data(value)
        .map_err(|_| Error::new("internal_error", "cannot encode event frame"))
}
