mod auth;
mod db;
mod domain;
mod error;
mod handlers;
mod seed;
mod state;
mod templates;

use std::env;

use anyhow::Context;
use axum::{
    routing::{get, post},
    Router,
};
use tokio::net::TcpListener;
use tower_sessions::SessionManagerLayer;
use tower_sessions_sqlx_store::SqliteStore;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use crate::state::AppState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with(tracing_subscriber::fmt::layer())
        .init();

    let database_url =
        env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite:hospital_queue.db".to_string());
    let server_addr = env::var("SERVER_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".to_string());

    let pool = db::init_pool(&database_url)
        .await
        .context("Failed to initialize SQLite database pool")?;

    seed::seed_initial_data(&pool)
        .await
        .context("Failed to seed initial data")?;

    let session_store = SqliteStore::new(pool.clone());
    session_store
        .migrate()
        .await
        .context("Failed to migrate SQLite session store")?;

    let session_layer = SessionManagerLayer::new(session_store).with_secure(false);
    let state = AppState::new(pool);

    let app = Router::new()
        .route("/", get(handlers::index))
        .route("/display", get(handlers::display::display_page))
        .route("/sse/board", get(handlers::sse::board_sse))
        .route(
            "/sse/department/{id}",
            get(handlers::sse::department_sse),
        )
        .route(
            "/login",
            get(handlers::auth::login_page).post(handlers::auth::login_submit),
        )
        .route(
            "/register",
            get(handlers::auth::register_page).post(handlers::auth::register_submit),
        )
        .route("/logout", post(handlers::auth::logout))
        // Patient Portal
        .route("/patient", get(handlers::patient::dashboard))
        .route("/patient/panel", get(handlers::patient::panel_partial))
        .route("/patient/queues", post(handlers::patient::book_queue))
        .route(
            "/patient/queues/{id}/cancel",
            post(handlers::patient::cancel_queue),
        )
        // Staff Console
        .route("/staff", get(handlers::staff::dashboard))
        .route("/staff/panel", get(handlers::staff::panel_partial))
        .route("/staff/select-room", post(handlers::staff::select_room))
        .route("/staff/call-next", post(handlers::staff::call_next))
        .route(
            "/staff/queues/{id}/skip",
            post(handlers::staff::skip_queue),
        )
        .route(
            "/staff/queues/{id}/recall",
            post(handlers::staff::recall_queue),
        )
        .route(
            "/staff/queues/{id}/complete",
            post(handlers::staff::complete_queue),
        )
        .route(
            "/staff/queues/{id}/cancel",
            post(handlers::staff::cancel_queue),
        )
        // Admin Panel
        .route("/admin", get(handlers::admin::dashboard))
        .route("/admin/departments", post(handlers::admin::create_department))
        .route(
            "/admin/departments/{id}/toggle",
            post(handlers::admin::toggle_department),
        )
        .route("/admin/rooms", post(handlers::admin::create_room))
        .route(
            "/admin/rooms/{id}/toggle",
            post(handlers::admin::toggle_room),
        )
        .route("/admin/staff", post(handlers::admin::create_staff))
        .layer(session_layer)
        .with_state(state);

    let listener = TcpListener::bind(&server_addr)
        .await
        .with_context(|| format!("Failed to bind server to {server_addr}"))?;

    tracing::info!("Hospital Queue Management System running at http://{server_addr}");
    axum::serve(listener, app).await?;

    Ok(())
}