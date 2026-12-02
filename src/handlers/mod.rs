pub mod admin;
pub mod auth;
pub mod display;
pub mod patient;
pub mod sse;
pub mod staff;

use askama::Template;
use axum::extract::State;

use crate::{
    auth::{AuthUser, OptionalAuthUser},
    error::AppError,
    state::AppState,
    templates::HtmlTemplate,
};

#[derive(Template)]
#[template(path = "index.html")]
pub struct IndexTemplate {
    pub current_user: Option<AuthUser>,
    pub department_count: i64,
    pub room_count: i64,
    pub active_subscribers: usize,
}

pub async fn index(
    State(state): State<AppState>,
    OptionalAuthUser(current_user): OptionalAuthUser,
) -> Result<HtmlTemplate<IndexTemplate>, AppError> {
    let department_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM departments WHERE is_active = 1")
            .fetch_one(&state.db)
            .await?;

    let room_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rooms WHERE is_active = 1")
        .fetch_one(&state.db)
        .await?;

    Ok(HtmlTemplate(IndexTemplate {
        current_user,
        department_count,
        room_count,
        active_subscribers: state.queue_tx.receiver_count(),
    }))
}