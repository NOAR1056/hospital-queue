use askama::Template;
use axum::{
    extract::{Path, State},
    response::IntoResponse,
    Form,
};
use serde::Deserialize;
use sqlx::{FromRow, SqlitePool};

use crate::{
    auth::{AuthUser, PatientUser},
    domain::queue::{format_queue_code, today_local_date, QueueStatus},
    error::AppError,
    state::{AppState, QueueEvent},
    templates::HtmlTemplate,
};

#[derive(Debug, Clone)]
pub struct PatientDeptCardView {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub waiting_count: i64,
    pub calling_code: Option<String>,
    pub user_has_active: bool,
}

#[derive(Debug, Clone)]
pub struct PatientActiveQueueView {
    pub id: i64,
    pub department_code: String,
    pub department_name: String,
    pub queue_code: String,
    pub status_code: String,
    pub status_label: String,
    pub badge_class: String,
    pub room_name: Option<String>,
    pub queues_ahead: i64,
    pub can_cancel: bool,
    pub created_at: String,
    pub called_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PatientHistoryView {
    pub queue_date: String,
    pub department_code: String,
    pub department_name: String,
    pub queue_code: String,
    pub status_label: String,
    pub badge_class: String,
    pub room_name: String,
    pub created_at: String,
    pub completed_at: String,
}

#[derive(Debug, FromRow)]
struct PatientDeptRow {
    id: i64,
    code: String,
    name: String,
    waiting_count: i64,
    calling_code: Option<String>,
    user_has_active: i64,
}

#[derive(Debug, FromRow)]
struct PatientActiveQueueRow {
    id: i64,
    department_code: String,
    department_name: String,
    queue_code: String,
    status: String,
    room_name: Option<String>,
    created_at: String,
    called_at: Option<String>,
    queues_ahead: i64,
}

#[derive(Debug, FromRow)]
struct PatientHistoryRow {
    queue_date: String,
    department_code: String,
    department_name: String,
    queue_code: String,
    status: String,
    room_name: Option<String>,
    created_at: String,
    completed_at: Option<String>,
}

#[derive(Debug, FromRow)]
struct ActiveDepartmentInfo {
    id: i64,
    code: String,
    name: String,
}

#[derive(Debug, FromRow)]
struct PatientCancelTargetRow {
    id: i64,
    department_id: i64,
    department_code: String,
    queue_code: String,
    status: String,
}

#[derive(Debug, Deserialize)]
pub struct BookQueueForm {
    pub department_id: i64,
}

#[derive(Template)]
#[template(path = "patient/dashboard.html")]
pub struct PatientDashboardTemplate {
    pub current_user: Option<AuthUser>,
    pub user: AuthUser,
    pub today_date: String,
    pub departments: Vec<PatientDeptCardView>,
    pub active_queues: Vec<PatientActiveQueueView>,
    pub history: Vec<PatientHistoryView>,
    pub flash_error: Option<String>,
    pub flash_success: Option<String>,
}

#[derive(Template)]
#[template(path = "partials/patient_panel.html")]
pub struct PatientPanelPartial {
    pub today_date: String,
    pub departments: Vec<PatientDeptCardView>,
    pub active_queues: Vec<PatientActiveQueueView>,
    pub history: Vec<PatientHistoryView>,
    pub flash_error: Option<String>,
    pub flash_success: Option<String>,
}

struct PatientPanelData {
    today_date: String,
    departments: Vec<PatientDeptCardView>,
    active_queues: Vec<PatientActiveQueueView>,
    history: Vec<PatientHistoryView>,
}

async fn load_patient_panel_data(
    pool: &SqlitePool,
    patient_id: i64,
) -> Result<PatientPanelData, AppError> {
    let today = today_local_date();

    let dept_rows = sqlx::query_as::<_, PatientDeptRow>(
        r#"
        SELECT
            d.id,
            d.code,
            d.name,
            (
                SELECT COUNT(*)
                FROM queues q
                WHERE q.queue_date = ? AND q.department_id = d.id AND q.status = 'waiting'
            ) AS waiting_count,
            (
                SELECT q.queue_code
                FROM queues q
                WHERE q.queue_date = ? AND q.department_id = d.id AND q.status = 'calling'
                ORDER BY q.called_at DESC, q.id DESC
                LIMIT 1
            ) AS calling_code,
            (
                SELECT COUNT(*)
                FROM queues q
                WHERE q.queue_date = ? AND q.department_id = d.id AND q.patient_id = ?
                  AND q.status IN ('waiting', 'calling')
            ) AS user_has_active
        FROM departments d
        WHERE d.is_active = 1
        ORDER BY d.code ASC
        "#,
    )
    .bind(&today)
    .bind(&today)
    .bind(&today)
    .bind(patient_id)
    .fetch_all(pool)
    .await?;

    let departments = dept_rows
        .into_iter()
        .map(|row| PatientDeptCardView {
            id: row.id,
            code: row.code,
            name: row.name,
            waiting_count: row.waiting_count,
            calling_code: row.calling_code,
            user_has_active: row.user_has_active > 0,
        })
        .collect();

    let active_rows = sqlx::query_as::<_, PatientActiveQueueRow>(
        r#"
        SELECT
            q.id,
            d.code AS department_code,
            d.name AS department_name,
            q.queue_code,
            q.status,
            r.name AS room_name,
            q.created_at,
            q.called_at,
            CASE
                WHEN q.status = 'waiting' THEN (
                    SELECT COUNT(*)
                    FROM queues q2
                    WHERE q2.queue_date = q.queue_date
                      AND q2.department_id = q.department_id
                      AND q2.status = 'waiting'
                      AND q2.queue_seq < q.queue_seq
                )
                ELSE 0
            END AS queues_ahead
        FROM queues q
        INNER JOIN departments d ON d.id = q.department_id
        LEFT JOIN rooms r ON r.id = q.room_id
        WHERE q.patient_id = ?
          AND q.queue_date = ?
          AND q.status IN ('waiting', 'calling', 'skipped')
        ORDER BY
            CASE q.status
                WHEN 'calling' THEN 0
                WHEN 'waiting' THEN 1
                ELSE 2
            END,
            q.created_at DESC
        "#,
    )
    .bind(patient_id)
    .bind(&today)
    .fetch_all(pool)
    .await?;

    let mut active_queues = Vec::with_capacity(active_rows.len());
    for row in active_rows {
        let status = QueueStatus::try_from(row.status.as_str())?;
        active_queues.push(PatientActiveQueueView {
            id: row.id,
            department_code: row.department_code,
            department_name: row.department_name,
            queue_code: row.queue_code,
            status_code: status.as_str().to_string(),
            status_label: status.thai_label().to_string(),
            badge_class: status.badge_class().to_string(),
            room_name: row.room_name,
            queues_ahead: row.queues_ahead,
            can_cancel: status.can_transition_to(QueueStatus::Cancelled),
            created_at: row.created_at,
            called_at: row.called_at,
        });
    }

    let history_rows = sqlx::query_as::<_, PatientHistoryRow>(
        r#"
        SELECT
            q.queue_date,
            d.code AS department_code,
            d.name AS department_name,
            q.queue_code,
            q.status,
            r.name AS room_name,
            q.created_at,
            q.completed_at
        FROM queues q
        INNER JOIN departments d ON d.id = q.department_id
        LEFT JOIN rooms r ON r.id = q.room_id
        WHERE q.patient_id = ?
          AND (q.queue_date < ? OR q.status IN ('completed', 'cancelled'))
        ORDER BY q.queue_date DESC, q.id DESC
        LIMIT 20
        "#,
    )
    .bind(patient_id)
    .bind(&today)
    .fetch_all(pool)
    .await?;

    let mut history = Vec::with_capacity(history_rows.len());
    for row in history_rows {
        let status = QueueStatus::try_from(row.status.as_str())?;
        history.push(PatientHistoryView {
            queue_date: row.queue_date,
            department_code: row.department_code,
            department_name: row.department_name,
            queue_code: row.queue_code,
            status_label: status.thai_label().to_string(),
            badge_class: status.badge_class().to_string(),
            room_name: row.room_name.unwrap_or_else(|| "-".to_string()),
            created_at: row.created_at,
            completed_at: row.completed_at.unwrap_or_else(|| "-".to_string()),
        });
    }

    Ok(PatientPanelData {
        today_date: today,
        departments,
        active_queues,
        history,
    })
}

pub async fn dashboard(
    PatientUser(user): PatientUser,
    State(state): State<AppState>,
) -> Result<HtmlTemplate<PatientDashboardTemplate>, AppError> {
    let data = load_patient_panel_data(&state.db, user.id).await?;

    Ok(HtmlTemplate(PatientDashboardTemplate {
        current_user: Some(user.clone()),
        user,
        today_date: data.today_date,
        departments: data.departments,
        active_queues: data.active_queues,
        history: data.history,
        flash_error: None,
        flash_success: None,
    }))
}

pub async fn panel_partial(
    PatientUser(user): PatientUser,
    State(state): State<AppState>,
) -> Result<HtmlTemplate<PatientPanelPartial>, AppError> {
    let data = load_patient_panel_data(&state.db, user.id).await?;

    Ok(HtmlTemplate(PatientPanelPartial {
        today_date: data.today_date,
        departments: data.departments,
        active_queues: data.active_queues,
        history: data.history,
        flash_error: None,
        flash_success: None,
    }))
}

pub async fn book_queue(
    PatientUser(user): PatientUser,
    State(state): State<AppState>,
    Form(form): Form<BookQueueForm>,
) -> Result<impl IntoResponse, AppError> {
    let today = today_local_date();
    let mut flash_error = None;
    let mut flash_success = None;

    let department = sqlx::query_as::<_, ActiveDepartmentInfo>(
        r#"
        SELECT id, code, name
        FROM departments
        WHERE id = ? AND is_active = 1
        "#,
    )
    .bind(form.department_id)
    .fetch_optional(&state.db)
    .await?;

    if let Some(dept) = department {
        let mut booked = false;

        // Retry loop handles rare concurrent daily queue_seq collisions while catching
        // the anti-spam partial unique index cleanly.
        for _ in 0..5 {
            let mut tx = state.db.begin().await?;

            let next_seq: i64 = sqlx::query_scalar(
                r#"
                SELECT COALESCE(MAX(queue_seq), 0) + 1
                FROM queues
                WHERE queue_date = ? AND department_id = ?
                "#,
            )
            .bind(&today)
            .bind(dept.id)
            .fetch_one(&mut *tx)
            .await?;

            let queue_code = format_queue_code(&dept.code, next_seq);

            let insert_res = sqlx::query(
                r#"
                INSERT INTO queues (queue_date, department_id, patient_id, queue_seq, queue_code, status)
                VALUES (?, ?, ?, ?, ?, ?)
                "#,
            )
            .bind(&today)
            .bind(dept.id)
            .bind(user.id)
            .bind(next_seq)
            .bind(&queue_code)
            .bind(QueueStatus::Waiting.as_str())
            .execute(&mut *tx)
            .await;

            match insert_res {
                Ok(_) => {
                    tx.commit().await?;
                    state.publish_queue_event(QueueEvent {
                        event_type: "booked".to_string(),
                        department_id: dept.id,
                        department_code: dept.code.clone(),
                        queue_code: queue_code.clone(),
                        room_name: None,
                        status: QueueStatus::Waiting.as_str().to_string(),
                    });
                    flash_success = Some(format!(
                        "จองคิวแผนก{} สำเร็จ! หมายเลขคิวของคุณคือ {}",
                        dept.name, queue_code
                    ));
                    booked = true;
                    break;
                }
                Err(sqlx::Error::Database(db_err)) if db_err.is_unique_violation() => {
                    let _ = tx.rollback().await;

                    let existing_code: Option<String> = sqlx::query_scalar(
                        r#"
                        SELECT queue_code
                        FROM queues
                        WHERE queue_date = ?
                          AND department_id = ?
                          AND patient_id = ?
                          AND status IN ('waiting', 'calling')
                        LIMIT 1
                        "#,
                    )
                    .bind(&today)
                    .bind(dept.id)
                    .bind(user.id)
                    .fetch_optional(&state.db)
                    .await?;

                    if let Some(code) = existing_code {
                        flash_error = Some(format!(
                            "ไม่สามารถจองซ้ำได้: คุณมีคิวที่กำลังใช้งานในแผนก{} อยู่แล้ว (หมายเลข {}) กรุณาใช้คิวเดิมหรือยกเลิกก่อนจองใหม่",
                            dept.name, code
                        ));
                        booked = true;
                        break;
                    }
                    // Otherwise it was a concurrent queue_seq collision; retry next sequence
                }
                Err(err) => {
                    let _ = tx.rollback().await;
                    return Err(AppError::Database(err));
                }
            }
        }

        if !booked {
            flash_error = Some(
                "มีผู้ใช้งานจองคิวพร้อมกันจำนวนมาก กรุณากดจองคิวใหม่อีกครั้ง".to_string(),
            );
        }
    } else {
        flash_error = Some("ไม่พบแผนกที่เลือก หรือแผนกนี้ปิดให้บริการชั่วคราว".to_string());
    }

    let data = load_patient_panel_data(&state.db, user.id).await?;

    Ok(HtmlTemplate(PatientPanelPartial {
        today_date: data.today_date,
        departments: data.departments,
        active_queues: data.active_queues,
        history: data.history,
        flash_error,
        flash_success,
    }))
}

pub async fn cancel_queue(
    PatientUser(user): PatientUser,
    State(state): State<AppState>,
    Path(queue_id): Path<i64>,
) -> Result<impl IntoResponse, AppError> {
    let today = today_local_date();
    let mut flash_error = None;
    let mut flash_success = None;

    let mut tx = state.db.begin().await?;

    let target = sqlx::query_as::<_, PatientCancelTargetRow>(
        r#"
        SELECT
            q.id,
            q.department_id,
            d.code AS department_code,
            q.queue_code,
            q.status
        FROM queues q
        INNER JOIN departments d ON d.id = q.department_id
        WHERE q.id = ? AND q.patient_id = ? AND q.queue_date = ?
        "#,
    )
    .bind(queue_id)
    .bind(user.id)
    .bind(&today)
    .fetch_optional(&mut *tx)
    .await?;

    match target {
        Some(row) => {
            let current_status = QueueStatus::try_from(row.status.as_str())?;
            match current_status.transition_to(QueueStatus::Cancelled) {
                Ok(next_status) => {
                    let updated = sqlx::query(
                        r#"
                        UPDATE queues
                        SET status = ?
                        WHERE id = ? AND status = ?
                        "#,
                    )
                    .bind(next_status.as_str())
                    .bind(row.id)
                    .bind(current_status.as_str())
                    .execute(&mut *tx)
                    .await?;

                    if updated.rows_affected() == 1 {
                        tx.commit().await?;
                        state.publish_queue_event(QueueEvent {
                            event_type: "cancelled".to_string(),
                            department_id: row.department_id,
                            department_code: row.department_code,
                            queue_code: row.queue_code.clone(),
                            room_name: None,
                            status: next_status.as_str().to_string(),
                        });
                        flash_success = Some(format!(
                            "ยกเลิกคิวหมายเลข {} เรียบร้อยแล้ว",
                            row.queue_code
                        ));
                    } else {
                        let _ = tx.rollback().await;
                        flash_error = Some(
                            "สถานะคิวมีการเปลี่ยนแปลงก่อนหน้านี้ กรุณาตรวจสอบสถานะล่าสุด"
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
        None => {
            let _ = tx.rollback().await;
            flash_error = Some("ไม่พบคิวที่ต้องการยกเลิก หรือคุณไม่มีสิทธิ์ดำเนินการกับคิวนี้".to_string());
        }
    }

    let data = load_patient_panel_data(&state.db, user.id).await?;

    Ok(HtmlTemplate(PatientPanelPartial {
        today_date: data.today_date,
        departments: data.departments,
        active_queues: data.active_queues,
        history: data.history,
        flash_error,
        flash_success,
    }))
}