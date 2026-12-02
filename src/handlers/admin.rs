use askama::Template;
use axum::{
    extract::{Path, State},
    response::IntoResponse,
    Form,
};
use serde::Deserialize;
use sqlx::{FromRow, SqlitePool};

use crate::{
    auth::{password::hash_password, AdminUser, AuthUser, Role},
    error::AppError,
    state::AppState,
    templates::HtmlTemplate,
};

#[derive(Debug, Clone)]
pub struct DepartmentAdminView {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct DepartmentOption {
    pub id: i64,
    pub code: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct RoomAdminView {
    pub id: i64,
    pub department_code: String,
    pub department_name: String,
    pub department_is_active: bool,
    pub name: String,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct StaffAdminView {
    pub username: String,
    pub full_name: String,
    pub phone: String,
    pub role_label: String,
    pub is_admin: bool,
    pub created_at: String,
}

#[derive(Debug, FromRow)]
struct DepartmentRow {
    id: i64,
    code: String,
    name: String,
    is_active: i64,
}

#[derive(Debug, FromRow)]
struct RoomRow {
    id: i64,
    department_code: String,
    department_name: String,
    department_is_active: i64,
    name: String,
    is_active: i64,
}

#[derive(Debug, FromRow)]
struct StaffRow {
    username: String,
    full_name: String,
    phone: Option<String>,
    role: String,
    created_at: String,
}

#[derive(Template)]
#[template(path = "admin/dashboard.html")]
pub struct AdminDashboardTemplate {
    pub current_user: Option<AuthUser>,
    pub departments: Vec<DepartmentAdminView>,
    pub active_departments: Vec<DepartmentOption>,
    pub include_oob_select: bool,
    pub dept_error: Option<String>,
    pub dept_success: Option<String>,
    pub rooms: Vec<RoomAdminView>,
    pub room_error: Option<String>,
    pub room_success: Option<String>,
    pub staff_list: Vec<StaffAdminView>,
    pub staff_error: Option<String>,
    pub staff_success: Option<String>,
}

#[derive(Template)]
#[template(path = "partials/admin_departments.html")]
pub struct AdminDepartmentsPartial {
    pub departments: Vec<DepartmentAdminView>,
    pub active_departments: Vec<DepartmentOption>,
    pub include_oob_select: bool,
    pub dept_error: Option<String>,
    pub dept_success: Option<String>,
}

#[derive(Template)]
#[template(path = "partials/admin_rooms.html")]
pub struct AdminRoomsPartial {
    pub rooms: Vec<RoomAdminView>,
    pub active_departments: Vec<DepartmentOption>,
    pub room_error: Option<String>,
    pub room_success: Option<String>,
}

#[derive(Template)]
#[template(path = "partials/admin_staff.html")]
pub struct AdminStaffPartial {
    pub staff_list: Vec<StaffAdminView>,
    pub staff_error: Option<String>,
    pub staff_success: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateDepartmentForm {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateRoomForm {
    pub department_id: i64,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateStaffForm {
    pub username: String,
    pub full_name: String,
    pub phone: String,
    pub password: String,
    pub confirm_password: String,
}

async fn fetch_departments(
    pool: &SqlitePool,
) -> Result<(Vec<DepartmentAdminView>, Vec<DepartmentOption>), AppError> {
    let rows = sqlx::query_as::<_, DepartmentRow>(
        r#"
        SELECT id, code, name, is_active
        FROM departments
        ORDER BY code ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    let mut all = Vec::with_capacity(rows.len());
    let mut active = Vec::new();

    for row in rows {
        let is_active = row.is_active != 0;
        if is_active {
            active.push(DepartmentOption {
                id: row.id,
                code: row.code.clone(),
                name: row.name.clone(),
            });
        }
        all.push(DepartmentAdminView {
            id: row.id,
            code: row.code,
            name: row.name,
            is_active,
        });
    }

    Ok((all, active))
}

async fn fetch_rooms(pool: &SqlitePool) -> Result<Vec<RoomAdminView>, AppError> {
    let rows = sqlx::query_as::<_, RoomRow>(
        r#"
        SELECT
            r.id,
            d.code AS department_code,
            d.name AS department_name,
            d.is_active AS department_is_active,
            r.name,
            r.is_active
        FROM rooms r
        INNER JOIN departments d ON d.id = r.department_id
        ORDER BY d.code ASC, r.name ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| RoomAdminView {
            id: row.id,
            department_code: row.department_code,
            department_name: row.department_name,
            department_is_active: row.department_is_active != 0,
            name: row.name,
            is_active: row.is_active != 0,
        })
        .collect())
}

async fn fetch_staff_accounts(pool: &SqlitePool) -> Result<Vec<StaffAdminView>, AppError> {
    let rows = sqlx::query_as::<_, StaffRow>(
        r#"
        SELECT username, full_name, phone, role, created_at
        FROM users
        WHERE role IN ('staff', 'admin')
        ORDER BY CASE WHEN role = 'admin' THEN 0 ELSE 1 END, id ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let is_admin = row.role == Role::Admin.as_str();
            let role_label = if is_admin {
                "ผู้ดูแลระบบ".to_string()
            } else {
                "เจ้าหน้าที่เรียกคิว".to_string()
            };
            StaffAdminView {
                username: row.username,
                full_name: row.full_name,
                phone: row.phone.unwrap_or_else(|| "-".to_string()),
                role_label,
                is_admin,
                created_at: row.created_at,
            }
        })
        .collect())
}

pub async fn dashboard(
    AdminUser(user): AdminUser,
    State(state): State<AppState>,
) -> Result<HtmlTemplate<AdminDashboardTemplate>, AppError> {
    let (departments, active_departments) = fetch_departments(&state.db).await?;
    let rooms = fetch_rooms(&state.db).await?;
    let staff_list = fetch_staff_accounts(&state.db).await?;

    Ok(HtmlTemplate(AdminDashboardTemplate {
        current_user: Some(user),
        departments,
        active_departments,
        include_oob_select: false,
        dept_error: None,
        dept_success: None,
        rooms,
        room_error: None,
        room_success: None,
        staff_list,
        staff_error: None,
        staff_success: None,
    }))
}

pub async fn create_department(
    AdminUser(_user): AdminUser,
    State(state): State<AppState>,
    Form(form): Form<CreateDepartmentForm>,
) -> Result<impl IntoResponse, AppError> {
    let code = form.code.trim().to_uppercase();
    let name = form.name.trim().to_string();

    let mut dept_error = None;
    let mut dept_success = None;

    if code.is_empty() || code.len() > 5 || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
        dept_error = Some("รหัสแผนกต้องเป็นภาษาอังกฤษหรือตัวเลข 1–5 ตัวอักษร (เช่น A, D, P)".to_string());
    } else if name.is_empty() {
        dept_error = Some("กรุณากรอกชื่อแผนก".to_string());
    } else {
        let insert_res = sqlx::query(
            r#"
            INSERT INTO departments (code, name, is_active)
            VALUES (?, ?, 1)
            "#,
        )
        .bind(&code)
        .bind(&name)
        .execute(&state.db)
        .await;

        match insert_res {
            Ok(_) => {
                dept_success = Some(format!("เพิ่มแผนก \"{name}\" ({code}) เรียบร้อยแล้ว"));
            }
            Err(sqlx::Error::Database(db_err)) if db_err.is_unique_violation() => {
                dept_error = Some("รหัสแผนกหรือชื่อแผนกนี้มีอยู่ในระบบแล้ว".to_string());
            }
            Err(err) => return Err(AppError::Database(err)),
        }
    }

    let (departments, active_departments) = fetch_departments(&state.db).await?;

    Ok(HtmlTemplate(AdminDepartmentsPartial {
        departments,
        active_departments,
        include_oob_select: true,
        dept_error,
        dept_success,
    }))
}

pub async fn toggle_department(
    AdminUser(_user): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<impl IntoResponse, AppError> {
    let updated = sqlx::query(
        r#"
        UPDATE departments
        SET is_active = CASE WHEN is_active = 1 THEN 0 ELSE 1 END
        WHERE id = ?
        "#,
    )
    .bind(id)
    .execute(&state.db)
    .await?;

    if updated.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }

    let (departments, active_departments) = fetch_departments(&state.db).await?;

    Ok(HtmlTemplate(AdminDepartmentsPartial {
        departments,
        active_departments,
        include_oob_select: true,
        dept_error: None,
        dept_success: Some("อัปเดตสถานะแผนกเรียบร้อยแล้ว".to_string()),
    }))
}

pub async fn create_room(
    AdminUser(_user): AdminUser,
    State(state): State<AppState>,
    Form(form): Form<CreateRoomForm>,
) -> Result<impl IntoResponse, AppError> {
    let name = form.name.trim().to_string();
    let mut room_error = None;
    let mut room_success = None;

    if name.is_empty() {
        room_error = Some("กรุณากรอกชื่อห้องตรวจ".to_string());
    } else {
        let dept_exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM departments WHERE id = ?")
                .bind(form.department_id)
                .fetch_optional(&state.db)
                .await?;

        if dept_exists.is_none() {
            room_error = Some("ไม่พบแผนกที่เลือก กรุณาเลือกแผนกใหม่อีกครั้ง".to_string());
        } else {
            let insert_res = sqlx::query(
                r#"
                INSERT INTO rooms (department_id, name, is_active)
                VALUES (?, ?, 1)
                "#,
            )
            .bind(form.department_id)
            .bind(&name)
            .execute(&state.db)
            .await;

            match insert_res {
                Ok(_) => {
                    room_success = Some(format!("เพิ่มห้องตรวจ \"{name}\" เรียบร้อยแล้ว"));
                }
                Err(sqlx::Error::Database(db_err)) if db_err.is_unique_violation() => {
                    room_error = Some("ชื่อห้องตรวจนี้มีอยู่แล้วในแผนกที่เลือก".to_string());
                }
                Err(err) => return Err(AppError::Database(err)),
            }
        }
    }

    let (_, active_departments) = fetch_departments(&state.db).await?;
    let rooms = fetch_rooms(&state.db).await?;

    Ok(HtmlTemplate(AdminRoomsPartial {
        rooms,
        active_departments,
        room_error,
        room_success,
    }))
}

pub async fn toggle_room(
    AdminUser(_user): AdminUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<impl IntoResponse, AppError> {
    let updated = sqlx::query(
        r#"
        UPDATE rooms
        SET is_active = CASE WHEN is_active = 1 THEN 0 ELSE 1 END
        WHERE id = ?
        "#,
    )
    .bind(id)
    .execute(&state.db)
    .await?;

    if updated.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }

    let (_, active_departments) = fetch_departments(&state.db).await?;
    let rooms = fetch_rooms(&state.db).await?;

    Ok(HtmlTemplate(AdminRoomsPartial {
        rooms,
        active_departments,
        room_error: None,
        room_success: Some("อัปเดตสถานะห้องตรวจเรียบร้อยแล้ว".to_string()),
    }))
}

pub async fn create_staff(
    AdminUser(_user): AdminUser,
    State(state): State<AppState>,
    Form(form): Form<CreateStaffForm>,
) -> Result<impl IntoResponse, AppError> {
    let username = form.username.trim().to_lowercase();
    let full_name = form.full_name.trim().to_string();
    let phone = form.phone.trim().to_string();

    let mut staff_error = None;
    let mut staff_success = None;

    if username.len() < 3 || username.len() > 32 {
        staff_error = Some("ชื่อผู้ใช้ต้องมีความยาวระหว่าง 3 ถึง 32 ตัวอักษร".to_string());
    } else if !username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        staff_error =
            Some("ชื่อผู้ใช้ต้องประกอบด้วยตัวอักษรภาษาอังกฤษ ตัวเลข _ หรือ - เท่านั้น".to_string());
    } else if full_name.is_empty() {
        staff_error = Some("กรุณากรอกชื่อ-นามสกุลเจ้าหน้าที่".to_string());
    } else if form.password.len() < 6 {
        staff_error = Some("รหัสผ่านต้องมีความยาวอย่างน้อย 6 ตัวอักษร".to_string());
    } else if form.password != form.confirm_password {
        staff_error = Some("รหัสผ่านและยืนยันรหัสผ่านไม่ตรงกัน".to_string());
    } else {
        let password_hash = hash_password(form.password).await?;
        let phone_opt = if phone.is_empty() { None } else { Some(phone) };

        let insert_res = sqlx::query(
            r#"
            INSERT INTO users (username, password_hash, full_name, phone, role)
            VALUES (?, ?, ?, ?, ?)
            "#,
        )
        .bind(&username)
        .bind(password_hash)
        .bind(&full_name)
        .bind(phone_opt)
        .bind(Role::Staff.as_str())
        .execute(&state.db)
        .await;

        match insert_res {
            Ok(_) => {
                staff_success = Some(format!(
                    "สร้างบัญชีเจ้าหน้าที่ \"{full_name}\" ({username}) เรียบร้อยแล้ว"
                ));
            }
            Err(sqlx::Error::Database(db_err)) if db_err.is_unique_violation() => {
                staff_error = Some("ชื่อผู้ใช้นี้ถูกใช้งานแล้ว กรุณาเลือกชื่อผู้ใช้อื่น".to_string());
            }
            Err(err) => return Err(AppError::Database(err)),
        }
    }

    let staff_list = fetch_staff_accounts(&state.db).await?;

    Ok(HtmlTemplate(AdminStaffPartial {
        staff_list,
        staff_error,
        staff_success,
    }))
}