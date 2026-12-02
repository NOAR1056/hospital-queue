use askama::Template;
use axum::{
    extract::{Path, State},
    response::IntoResponse,
    Form,
};
use serde::Deserialize;
use sqlx::{FromRow, SqlitePool};
use tower_sessions::Session;

use crate::{
    auth::{AuthUser, StaffUser},
    domain::queue::{today_local_date, QueueStatus},
    error::AppError,
    state::{AppState, QueueEvent},
    templates::HtmlTemplate,
};

const SESSION_STAFF_ROOM_ID_KEY: &str = "staff_room_id";

#[derive(Debug, Clone, FromRow)]
pub struct StaffRoomOption {
    pub id: i64,
    pub name: String,
    pub department_id: i64,
    pub department_code: String,
    pub department_name: String,
}

#[derive(Debug, Clone)]
pub struct StaffQueueItem {
    pub id: i64,
    pub queue_code: String,
    pub patient_name: String,
    pub patient_phone: String,
    pub room_name: String,
    pub created_at: String,
    pub called_at: String,
}

#[derive(Debug, FromRow)]
struct StaffQueueRow {
    id: i64,
    queue_code: String,
    status: String,
    room_id: Option<i64>,
    room_name: Option<String>,
    patient_name: String,
    patient_phone: Option<String>,
    created_at: String,
    called_at: Option<String>,
}

#[derive(Debug, FromRow)]
struct QueueActionRow {
    id: i64,
    queue_code: String,
    status: String,
    room_id: Option<i64>,
}

#[derive(Debug, FromRow)]
struct NextWaitingRow {
    id: i64,
    queue_code: String,
    status: String,
}

#[derive(Debug, Deserialize)]
pub struct SelectRoomForm {
    pub room_id: i64,
}

#[derive(Template)]
#[template(path = "staff/dashboard.html")]
pub struct StaffDashboardTemplate {
    pub current_user: Option<AuthUser>,
    pub user: AuthUser,
    pub today_date: String,
    pub available_rooms: Vec<StaffRoomOption>,
    pub selected_room: Option<StaffRoomOption>,
    pub selected_room_id: i64,
    pub current_calling: Option<StaffQueueItem>,
    pub other_rooms_calling: Vec<StaffQueueItem>,
    pub waiting_queues: Vec<StaffQueueItem>,
    pub skipped_queues: Vec<StaffQueueItem>,
    pub completed_count: usize,
    pub cancelled_count: usize,
    pub flash_error: Option<String>,
    pub flash_success: Option<String>,
}

#[derive(Template)]
#[template(path = "partials/staff_panel.html")]
pub struct StaffPanelPartial {
    pub available_rooms: Vec<StaffRoomOption>,
    pub selected_room: Option<StaffRoomOption>,
    pub selected_room_id: i64,
    pub current_calling: Option<StaffQueueItem>,
    pub other_rooms_calling: Vec<StaffQueueItem>,
    pub waiting_queues: Vec<StaffQueueItem>,
    pub skipped_queues: Vec<StaffQueueItem>,
    pub completed_count: usize,
    pub cancelled_count: usize,
    pub flash_error: Option<String>,
    pub flash_success: Option<String>,
}

struct StaffPanelData {
    today_date: String,
    available_rooms: Vec<StaffRoomOption>,
    selected_room: Option<StaffRoomOption>,
    selected_room_id: i64,
    current_calling: Option<StaffQueueItem>,
    other_rooms_calling: Vec<StaffQueueItem>,
    waiting_queues: Vec<StaffQueueItem>,
    skipped_queues: Vec<StaffQueueItem>,
    completed_count: usize,
    cancelled_count: usize,
}

async fn fetch_active_rooms(pool: &SqlitePool) -> Result<Vec<StaffRoomOption>, AppError> {
    let rooms = sqlx::query_as::<_, StaffRoomOption>(
        r#"
        SELECT
            r.id,
            r.name,
            d.id AS department_id,
            d.code AS department_code,
            d.name AS department_name
        FROM rooms r
        INNER JOIN departments d ON d.id = r.department_id
        WHERE r.is_active = 1 AND d.is_active = 1
        ORDER BY d.code ASC, r.name ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    Ok(rooms)
}

async fn get_selected_room(
    pool: &SqlitePool,
    session: &Session,
) -> Result<Option<StaffRoomOption>, AppError> {
    let stored_room_id: Option<i64> = session
        .get(SESSION_STAFF_ROOM_ID_KEY)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to read staff room from session: {e}")))?;

    let Some(room_id) = stored_room_id else {
        return Ok(None);
    };

    let room = sqlx::query_as::<_, StaffRoomOption>(
        r#"
        SELECT
            r.id,
            r.name,
            d.id AS department_id,
            d.code AS department_code,
            d.name AS department_name
        FROM rooms r
        INNER JOIN departments d ON d.id = r.department_id
        WHERE r.id = ? AND r.is_active = 1 AND d.is_active = 1
        "#,
    )
    .bind(room_id)
    .fetch_optional(pool)
    .await?;

    if room.is_none() {
        let _ = session.remove::<i64>(SESSION_STAFF_ROOM_ID_KEY).await;
    }

    Ok(room)
}

async fn load_staff_panel_data(
    pool: &SqlitePool,
    session: &Session,
) -> Result<StaffPanelData, AppError> {
    let today = today_local_date();
    let available_rooms = fetch_active_rooms(pool).await?;
    let selected_room = get_selected_room(pool, session).await?;
    let selected_room_id = selected_room.as_ref().map(|r| r.id).unwrap_or(0);

    let mut current_calling = None;
    let mut other_rooms_calling = Vec::new();
    let mut waiting_queues = Vec::new();
    let mut skipped_queues = Vec::new();
    let mut completed_count = 0usize;
    let mut cancelled_count = 0usize;

    if let Some(ref room) = selected_room {
        let rows = sqlx::query_as::<_, StaffQueueRow>(
            r#"
            SELECT
                q.id,
                q.queue_code,
                q.status,
                q.room_id,
                r.name AS room_name,
                u.full_name AS patient_name,
                u.phone AS patient_phone,
                q.created_at,
                q.called_at
            FROM queues q
            INNER JOIN users u ON u.id = q.patient_id
            LEFT JOIN rooms r ON r.id = q.room_id
            WHERE q.queue_date = ?
              AND q.department_id = ?
            ORDER BY q.queue_seq ASC
            "#,
        )
        .bind(&today)
        .bind(room.department_id)
        .fetch_all(pool)
        .await?;

        for row in rows {
            let status = QueueStatus::try_from(row.status.as_str())?;
            let item = StaffQueueItem {
                id: row.id,
                queue_code: row.queue_code,
                patient_name: row.patient_name,
                patient_phone: row.patient_phone.unwrap_or_else(|| "-".to_string()),
                room_name: row.room_name.unwrap_or_else(|| "-".to_string()),
                created_at: row.created_at,
                called_at: row.called_at.unwrap_or_else(|| "-".to_string()),
            };

            match status {
                QueueStatus::Calling => {
                    if row.room_id == Some(room.id) && current_calling.is_none() {
                        current_calling = Some(item);
                    } else {
                        other_rooms_calling.push(item);
                    }
                }
                QueueStatus::Waiting => waiting_queues.push(item),
                QueueStatus::Skipped => skipped_queues.push(item),
                QueueStatus::Completed => completed_count += 1,
                QueueStatus::Cancelled => cancelled_count += 1,
            }
        }
    }

    Ok(StaffPanelData {
        today_date: today,
        available_rooms,
        selected_room,
        selected_room_id,
        current_calling,
        other_rooms_calling,
        waiting_queues,
        skipped_queues,
        completed_count,
        cancelled_count,
    })
}

fn build_staff_partial(
    data: StaffPanelData,
    flash_error: Option<String>,
    flash_success: Option<String>,
) -> HtmlTemplate<StaffPanelPartial> {
    HtmlTemplate(StaffPanelPartial {
        available_rooms: data.available_rooms,
        selected_room: data.selected_room,
        selected_room_id: data.selected_room_id,
        current_calling: data.current_calling,
        other_rooms_calling: data.other_rooms_calling,
        waiting_queues: data.waiting_queues,
        skipped_queues: data.skipped_queues,
        completed_count: data.completed_count,
        cancelled_count: data.cancelled_count,
        flash_error,
        flash_success,
    })
}

pub async fn dashboard(
    StaffUser(user): StaffUser,
    State(state): State<AppState>,
    session: Session,
) -> Result<HtmlTemplate<StaffDashboardTemplate>, AppError> {
    let data = load_staff_panel_data(&state.db, &session).await?;

    Ok(HtmlTemplate(StaffDashboardTemplate {
        current_user: Some(user.clone()),
        user,
        today_date: data.today_date,
        available_rooms: data.available_rooms,
        selected_room: data.selected_room,
        selected_room_id: data.selected_room_id,
        current_calling: data.current_calling,
        other_rooms_calling: data.other_rooms_calling,
        waiting_queues: data.waiting_queues,
        skipped_queues: data.skipped_queues,
        completed_count: data.completed_count,
        cancelled_count: data.cancelled_count,
        flash_error: None,
        flash_success: None,
    }))
}

pub async fn panel_partial(
    StaffUser(_user): StaffUser,
    State(state): State<AppState>,
    session: Session,
) -> Result<HtmlTemplate<StaffPanelPartial>, AppError> {
    let data = load_staff_panel_data(&state.db, &session).await?;
    Ok(build_staff_partial(data, None, None))
}

pub async fn select_room(
    StaffUser(_user): StaffUser,
    State(state): State<AppState>,
    session: Session,
    Form(form): Form<SelectRoomForm>,
) -> Result<impl IntoResponse, AppError> {
    let mut flash_error = None;
    let mut flash_success = None;

    let room = sqlx::query_as::<_, StaffRoomOption>(
        r#"
        SELECT
            r.id,
            r.name,
            d.id AS department_id,
            d.code AS department_code,
            d.name AS department_name
        FROM rooms r
        INNER JOIN departments d ON d.id = r.department_id
        WHERE r.id = ? AND r.is_active = 1 AND d.is_active = 1
        "#,
    )
    .bind(form.room_id)
    .fetch_optional(&state.db)
    .await?;

    if let Some(room) = room {
        session
            .insert(SESSION_STAFF_ROOM_ID_KEY, room.id)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to save staff room in session: {e}")))?;
        flash_success = Some(format!(
            "เลือกประจำจุดบริการ: {} (แผนก{}) เรียบร้อยแล้ว",
            room.name, room.department_name
        ));
    } else {
        flash_error = Some("ไม่พบห้องตรวจที่เลือก หรือห้องตรวจปิดใช้งานอยู่".to_string());
    }

    let data = load_staff_panel_data(&state.db, &session).await?;
    Ok(build_staff_partial(data, flash_error, flash_success))
}

pub async fn call_next(
    StaffUser(user): StaffUser,
    State(state): State<AppState>,
    session: Session,
) -> Result<impl IntoResponse, AppError> {
    let today = today_local_date();
    let mut flash_error = None;
    let mut flash_success = None;

    let Some(room) = get_selected_room(&state.db, &session).await? else {
        let data = load_staff_panel_data(&state.db, &session).await?;
        return Ok(build_staff_partial(
            data,
            Some("กรุณาเลือกห้องตรวจประจำกะก่อนเรียกคิว".to_string()),
            None,
        ));
    };

    for _ in 0..3 {
        let mut tx = state.db.begin().await?;

        let existing_calling: Option<String> = sqlx::query_scalar(
            r#"
            SELECT queue_code
            FROM queues
            WHERE queue_date = ? AND room_id = ? AND status = 'calling'
            LIMIT 1
            "#,
        )
        .bind(&today)
        .bind(room.id)
        .fetch_optional(&mut *tx)
        .await?;

        if let Some(code) = existing_calling {
            let _ = tx.rollback().await;
            flash_error = Some(format!(
                "ห้องตรวจนี้กำลังให้บริการคิวหมายเลข {} อยู่ กรุณากด \"เสร็จสิ้น\" หรือ \"ข้ามคิว\" ก่อนเรียกคิวถัดไป",
                code
            ));
            break;
        }

        let next_waiting = sqlx::query_as::<_, NextWaitingRow>(
            r#"
            SELECT id, queue_code, status
            FROM queues
            WHERE queue_date = ? AND department_id = ? AND status = 'waiting'
            ORDER BY queue_seq ASC
            LIMIT 1
            "#,
        )
        .bind(&today)
        .bind(room.department_id)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(next_row) = next_waiting else {
            let _ = tx.rollback().await;
            flash_error = Some(format!(
                "ขณะนี้ไม่มีคิวที่กำลังรอในแผนก{}",
                room.department_name
            ));
            break;
        };

        let current_status = QueueStatus::try_from(next_row.status.as_str())?;
        let next_status = current_status.transition_to(QueueStatus::Calling)?;

        let updated = sqlx::query(
            r#"
            UPDATE queues
            SET status = ?,
                room_id = ?,
                called_by_staff_id = ?,
                called_at = datetime('now', 'localtime')
            WHERE id = ? AND status = ?
            "#,
        )
        .bind(next_status.as_str())
        .bind(room.id)
        .bind(user.id)
        .bind(next_row.id)
        .bind(current_status.as_str())
        .execute(&mut *tx)
        .await?;

        if updated.rows_affected() == 1 {
            tx.commit().await?;
            state.publish_queue_event(QueueEvent {
                event_type: "called".to_string(),
                department_id: room.department_id,
                department_code: room.department_code.clone(),
                queue_code: next_row.queue_code.clone(),
                room_name: Some(room.name.clone()),
                status: next_status.as_str().to_string(),
            });
            flash_success = Some(format!(
                "กำลังเรียกคิวหมายเลข {} เข้าสู่ {}",
                next_row.queue_code, room.name
            ));
            break;
        }

        let _ = tx.rollback().await;
    }

    let data = load_staff_panel_data(&state.db, &session).await?;
    Ok(build_staff_partial(data, flash_error, flash_success))
}

pub async fn skip_queue(
    StaffUser(_user): StaffUser,
    State(state): State<AppState>,
    session: Session,
    Path(queue_id): Path<i64>,
) -> Result<impl IntoResponse, AppError> {
    transition_room_queue(
        &state,
        &session,
        queue_id,
        QueueStatus::Skipped,
        "skipped",
        true,
        false,
        None,
    )
    .await
}

pub async fn complete_queue(
    StaffUser(_user): StaffUser,
    State(state): State<AppState>,
    session: Session,
    Path(queue_id): Path<i64>,
) -> Result<impl IntoResponse, AppError> {
    transition_room_queue(
        &state,
        &session,
        queue_id,
        QueueStatus::Completed,
        "completed",
        true,
        true,
        None,
    )
    .await
}

pub async fn recall_queue(
    StaffUser(user): StaffUser,
    State(state): State<AppState>,
    session: Session,
    Path(queue_id): Path<i64>,
) -> Result<impl IntoResponse, AppError> {
    transition_room_queue(
        &state,
        &session,
        queue_id,
        QueueStatus::Calling,
        "recalled",
        false,
        false,
        Some(user.id),
    )
    .await
}

pub async fn cancel_queue(
    StaffUser(_user): StaffUser,
    State(state): State<AppState>,
    session: Session,
    Path(queue_id): Path<i64>,
) -> Result<impl IntoResponse, AppError> {
    transition_room_queue(
        &state,
        &session,
        queue_id,
        QueueStatus::Cancelled,
        "cancelled",
        false,
        false,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn transition_room_queue(
    state: &AppState,
    session: &Session,
    queue_id: i64,
    target_status: QueueStatus,
    event_type: &str,
    require_same_room: bool,
    set_completed_at: bool,
    recall_staff_id: Option<i64>,
) -> Result<HtmlTemplate<StaffPanelPartial>, AppError> {
    let today = today_local_date();
    let mut flash_error = None;
    let mut flash_success = None;

    let Some(room) = get_selected_room(&state.db, session).await? else {
        let data = load_staff_panel_data(&state.db, session).await?;
        return Ok(build_staff_partial(
            data,
            Some("กรุณาเลือกห้องตรวจประจำกะก่อนดำเนินการ".to_string()),
            None,
        ));
    };

    let mut tx = state.db.begin().await?;

    // For Recall (Skipped -> Calling), prevent occupying a room that already has a calling queue
    if target_status == QueueStatus::Calling {
        let existing_calling: Option<String> = sqlx::query_scalar(
            r#"
            SELECT queue_code
            FROM queues
            WHERE queue_date = ? AND room_id = ? AND status = 'calling'
            LIMIT 1
            "#,
        )
        .bind(&today)
        .bind(room.id)
        .fetch_optional(&mut *tx)
        .await?;

        if let Some(code) = existing_calling {
            let _ = tx.rollback().await;
            let data = load_staff_panel_data(&state.db, session).await?;
            return Ok(build_staff_partial(
                data,
                Some(format!(
                    "ห้องตรวจนี้กำลังให้บริการคิวหมายเลข {} อยู่ กรุณาดำเนินการให้เสร็จสิ้นก่อนเรียกซ้ำ",
                    code
                )),
                None,
            ));
        }
    }

    let row = sqlx::query_as::<_, QueueActionRow>(
        r#"
        SELECT id, queue_code, status, room_id
        FROM queues
        WHERE id = ? AND queue_date = ? AND department_id = ?
        "#,
    )
    .bind(queue_id)
    .bind(&today)
    .bind(room.department_id)
    .fetch_optional(&mut *tx)
    .await?;

    match row {
        Some(queue) => {
            if require_same_room && queue.room_id != Some(room.id) {
                let _ = tx.rollback().await;
                flash_error = Some("คิวนี้ไม่ได้ถูกเรียกอยู่ในห้องตรวจที่คุณเลือก".to_string());
            } else {
                let current_status = QueueStatus::try_from(queue.status.as_str())?;
                match current_status.transition_to(target_status) {
                    Ok(next_status) => {
                        let updated = if let Some(staff_id) = recall_staff_id {
                            sqlx::query(
                                r#"
                                UPDATE queues
                                SET status = ?,
                                    room_id = ?,
                                    called_by_staff_id = ?,
                                    called_at = datetime('now', 'localtime')
                                WHERE id = ? AND status = ?
                                "#,
                            )
                            .bind(next_status.as_str())
                            .bind(room.id)
                            .bind(staff_id)
                            .bind(queue.id)
                            .bind(current_status.as_str())
                            .execute(&mut *tx)
                            .await?
                        } else if set_completed_at {
                            sqlx::query(
                                r#"
                                UPDATE queues
                                SET status = ?,
                                    completed_at = datetime('now', 'localtime')
                                WHERE id = ? AND status = ?
                                "#,
                            )
                            .bind(next_status.as_str())
                            .bind(queue.id)
                            .bind(current_status.as_str())
                            .execute(&mut *tx)
                            .await?
                        } else {
                            sqlx::query(
                                r#"
                                UPDATE queues
                                SET status = ?
                                WHERE id = ? AND status = ?
                                "#,
                            )
                            .bind(next_status.as_str())
                            .bind(queue.id)
                            .bind(current_status.as_str())
                            .execute(&mut *tx)
                            .await?
                        };

                        if updated.rows_affected() == 1 {
                            tx.commit().await?;
                            state.publish_queue_event(QueueEvent {
                                event_type: event_type.to_string(),
                                department_id: room.department_id,
                                department_code: room.department_code.clone(),
                                queue_code: queue.queue_code.clone(),
                                room_name: if next_status == QueueStatus::Calling {
                                    Some(room.name.clone())
                                } else {
                                    None
                                },
                                status: next_status.as_str().to_string(),
                            });

                            let action_msg = match next_status {
                                QueueStatus::Calling => format!(
                                    "เรียกซ้ำคิวหมายเลข {} เข้าสู่ {} เรียบร้อยแล้ว",
                                    queue.queue_code, room.name
                                ),
                                QueueStatus::Skipped => {
                                    format!("ข้ามคิวหมายเลข {} ชั่วคราวแล้ว", queue.queue_code)
                                }
                                QueueStatus::Completed => format!(
                                    "บันทึกการตรวจเสร็จสิ้นสำหรับคิวหมายเลข {} แล้ว",
                                    queue.queue_code
                                ),
                                QueueStatus::Cancelled => {
                                    format!("ยกเลิกคิวหมายเลข {} เรียบร้อยแล้ว", queue.queue_code)
                                }
                                QueueStatus::Waiting => {
                                    format!("อัปเดตคิวหมายเลข {} เรียบร้อยแล้ว", queue.queue_code)
                                }
                            };
                            flash_success = Some(action_msg);
                        } else {
                            let _ = tx.rollback().await;
                            flash_error = Some(
                                "สถานะคิวมีการเปลี่ยนแปลงก่อนหน้านี้ กรุณาตรวจสอบข้อมูลล่าสุด"
                                    .to_string(),
                            );
                        }
                    }
                    Err(AppError::BadRequest(msg)) => {
                        let _ = tx.rollback().await;
                        flash_error = Some(msg);
                    }
                    Err(err) => {
                        let _ = tx.rollback().await;
                        return Err(err);
                    }
                }
            }
        }
        None => {
            let _ = tx.rollback().await;
            flash_error = Some("ไม่พบหมายเลขคิวที่ต้องการดำเนินการในแผนกนี้".to_string());
        }
    }

    let data = load_staff_panel_data(&state.db, session).await?;
    Ok(build_staff_partial(data, flash_error, flash_success))
}