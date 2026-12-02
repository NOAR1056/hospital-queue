use askama::Template;
use axum::extract::State;
use sqlx::{FromRow, SqlitePool};

use crate::{
    auth::{AuthUser, OptionalAuthUser},
    domain::queue::today_local_date,
    error::AppError,
    state::AppState,
    templates::HtmlTemplate,
};

#[derive(Debug, Clone)]
pub struct DisplayCallingItem {
    pub queue_code: String,
    pub room_name: String,
    pub called_at: String,
}

#[derive(Debug, Clone)]
pub struct DisplayDepartmentCard {
    pub code: String,
    pub name: String,
    pub calling_items: Vec<DisplayCallingItem>,
    pub next_waiting_codes: Vec<String>,
    pub total_waiting: usize,
}

#[derive(Debug, Clone)]
pub struct LatestCallHighlight {
    pub queue_code: String,
    pub department_code: String,
    pub department_name: String,
    pub room_name: String,
    pub called_at: String,
}

#[derive(Debug, FromRow)]
struct DepartmentRow {
    id: i64,
    code: String,
    name: String,
}

#[derive(Debug, FromRow)]
struct CallingQueueRow {
    department_id: i64,
    department_code: String,
    department_name: String,
    queue_code: String,
    room_name: Option<String>,
    called_at: Option<String>,
}

#[derive(Debug, FromRow)]
struct WaitingQueueRow {
    department_id: i64,
    queue_code: String,
}

#[derive(Template)]
#[template(path = "display.html")]
pub struct DisplayPageTemplate {
    pub current_user: Option<AuthUser>,
    pub today_date: String,
    pub latest_call: Option<LatestCallHighlight>,
    pub departments: Vec<DisplayDepartmentCard>,
}

#[derive(Template)]
#[template(path = "partials/display_board.html")]
pub struct DisplayBoardPartial {
    pub latest_call: Option<LatestCallHighlight>,
    pub departments: Vec<DisplayDepartmentCard>,
}

pub struct DisplayBoardData {
    pub today_date: String,
    pub latest_call: Option<LatestCallHighlight>,
    pub departments: Vec<DisplayDepartmentCard>,
}

pub async fn load_display_board_data(pool: &SqlitePool) -> Result<DisplayBoardData, AppError> {
    let today = today_local_date();

    let dept_rows = sqlx::query_as::<_, DepartmentRow>(
        r#"
        SELECT id, code, name
        FROM departments
        WHERE is_active = 1
        ORDER BY code ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    let calling_rows = sqlx::query_as::<_, CallingQueueRow>(
        r#"
        SELECT
            q.department_id,
            d.code AS department_code,
            d.name AS department_name,
            q.queue_code,
            r.name AS room_name,
            q.called_at
        FROM queues q
        INNER JOIN departments d ON d.id = q.department_id
        LEFT JOIN rooms r ON r.id = q.room_id
        WHERE q.queue_date = ?
          AND q.status = 'calling'
          AND d.is_active = 1
        ORDER BY q.called_at DESC, q.id DESC
        "#,
    )
    .bind(&today)
    .fetch_all(pool)
    .await?;

    let waiting_rows = sqlx::query_as::<_, WaitingQueueRow>(
        r#"
        SELECT
            q.department_id,
            q.queue_code
        FROM queues q
        INNER JOIN departments d ON d.id = q.department_id
        WHERE q.queue_date = ?
          AND q.status = 'waiting'
          AND d.is_active = 1
        ORDER BY q.queue_seq ASC
        "#,
    )
    .bind(&today)
    .fetch_all(pool)
    .await?;

    let latest_call = calling_rows.first().map(|row| LatestCallHighlight {
        queue_code: row.queue_code.clone(),
        department_code: row.department_code.clone(),
        department_name: row.department_name.clone(),
        room_name: row
            .room_name
            .clone()
            .unwrap_or_else(|| "ห้องตรวจ".to_string()),
        called_at: row.called_at.clone().unwrap_or_else(|| "-".to_string()),
    });

    let mut departments = Vec::with_capacity(dept_rows.len());
    for dept in dept_rows {
        let calling_items: Vec<DisplayCallingItem> = calling_rows
            .iter()
            .filter(|c| c.department_id == dept.id)
            .map(|c| DisplayCallingItem {
                queue_code: c.queue_code.clone(),
                room_name: c
                    .room_name
                    .clone()
                    .unwrap_or_else(|| "ห้องตรวจ".to_string()),
                called_at: c.called_at.clone().unwrap_or_else(|| "-".to_string()),
            })
            .collect();

        let all_waiting: Vec<String> = waiting_rows
            .iter()
            .filter(|w| w.department_id == dept.id)
            .map(|w| w.queue_code.clone())
            .collect();

        let total_waiting = all_waiting.len();
        let next_waiting_codes = all_waiting.into_iter().take(5).collect();

        departments.push(DisplayDepartmentCard {
            code: dept.code,
            name: dept.name,
            calling_items,
            next_waiting_codes,
            total_waiting,
        });
    }

    Ok(DisplayBoardData {
        today_date: today,
        latest_call,
        departments,
    })
}

pub async fn render_display_board_html(pool: &SqlitePool) -> Result<String, AppError> {
    let data = load_display_board_data(pool).await?;
    let partial = DisplayBoardPartial {
        latest_call: data.latest_call,
        departments: data.departments,
    };

    partial
        .render()
        .map_err(|e| AppError::Internal(format!("Failed to render display board partial: {e}")))
}

pub async fn display_page(
    State(state): State<AppState>,
    OptionalAuthUser(current_user): OptionalAuthUser,
) -> Result<HtmlTemplate<DisplayPageTemplate>, AppError> {
    let data = load_display_board_data(&state.db).await?;

    Ok(HtmlTemplate(DisplayPageTemplate {
        current_user,
        today_date: data.today_date,
        latest_call: data.latest_call,
        departments: data.departments,
    }))
}