use serde::Serialize;
use sqlx::SqlitePool;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize)]
pub struct QueueEvent {
    pub event_type: String,
    pub department_id: i64,
    pub department_code: String,
    pub queue_code: String,
    pub room_name: Option<String>,
    pub status: String,
}

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub queue_tx: broadcast::Sender<QueueEvent>,
}

impl AppState {
    pub fn new(db: SqlitePool) -> Self {
        let (queue_tx, _) = broadcast::channel(256);
        Self { db, queue_tx }
    }

    pub fn publish_queue_event(&self, event: QueueEvent) {
        // Ignore SendError when no SSE clients are currently listening
        let _ = self.queue_tx.send(event);
    }
}