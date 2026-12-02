use std::{convert::Infallible, time::Duration};

use axum::{
    extract::{Path, State},
    response::sse::{Event, KeepAlive, KeepAliveStream, Sse},
};
use futures_util::{
    stream::{self, BoxStream},
    StreamExt,
};
use tokio_stream::wrappers::{errors::BroadcastStreamRecvError, BroadcastStream};

use crate::{handlers::display::render_display_board_html, state::AppState};

pub async fn board_sse(
    State(state): State<AppState>,
) -> Sse<KeepAliveStream<BoxStream<'static, Result<Event, Infallible>>>> {
    let rx = state.queue_tx.subscribe();
    let db = state.db.clone();

    let stream = BroadcastStream::new(rx).flat_map(move |msg| {
        let db = db.clone();
        stream::once(async move {
            let mut events: Vec<Result<Event, Infallible>> = Vec::with_capacity(3);

            match msg {
                Ok(queue_event) => {
                    if queue_event.status == "calling" {
                        if let Ok(payload) = serde_json::to_string(&queue_event) {
                            events.push(Ok(Event::default().event("queue-called").data(payload)));
                        }
                    }

                    match render_display_board_html(&db).await {
                        Ok(html) => {
                            events.push(Ok(Event::default().event("board-updated").data(html)));
                        }
                        Err(err) => {
                            tracing::error!("Failed to render display board HTML for SSE: {err}");
                        }
                    }

                    events.push(Ok(Event::default()
                        .event("queue-updated")
                        .data(queue_event.queue_code)));
                }
                Err(BroadcastStreamRecvError::Lagged(skipped)) => {
                    tracing::warn!("SSE board subscriber lagged by {skipped} messages; sending catch-up refresh");
                    if let Ok(html) = render_display_board_html(&db).await {
                        events.push(Ok(Event::default().event("board-updated").data(html)));
                    }
                    events.push(Ok(Event::default().event("queue-updated").data("refresh")));
                }
            }

            stream::iter(events)
        })
        .flatten()
    });

    Sse::new(stream.boxed()).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    )
}

pub async fn department_sse(
    State(state): State<AppState>,
    Path(department_id): Path<i64>,
) -> Sse<KeepAliveStream<BoxStream<'static, Result<Event, Infallible>>>> {
    let rx = state.queue_tx.subscribe();

    let stream = BroadcastStream::new(rx).filter_map(move |msg| async move {
        match msg {
            Ok(queue_event) if queue_event.department_id == department_id => Some(Ok(
                Event::default()
                    .event("queue-updated")
                    .data(queue_event.queue_code),
            )),
            Ok(_) => None,
            Err(BroadcastStreamRecvError::Lagged(skipped)) => {
                tracing::warn!(
                    "SSE department {department_id} subscriber lagged by {skipped} messages"
                );
                Some(Ok(Event::default().event("queue-updated").data("refresh")))
            }
        }
    });

    Sse::new(stream.boxed()).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    )
}