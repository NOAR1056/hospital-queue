use askama::Template;
use axum::{
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;
use sqlx::FromRow;
use tower_sessions::Session;

use crate::{
    auth::{
        password::{hash_password, verify_password},
        AuthUser, OptionalAuthUser, Role, SESSION_USER_ID_KEY,
    },
    error::AppError,
    state::AppState,
    templates::HtmlTemplate,
};

#[derive(Template)]
#[template(path = "auth/login.html")]
pub struct LoginTemplate {
    pub current_user: Option<AuthUser>,
    pub username: String,
    pub error: Option<String>,
    pub notice: Option<String>,
}

#[derive(Template)]
#[template(path = "auth/register.html")]
pub struct RegisterTemplate {
    pub current_user: Option<AuthUser>,
    pub username: String,
    pub full_name: String,
    pub phone: String,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LoginQuery {
    pub registered: Option<String>,
    pub logged_out: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LoginForm {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct RegisterForm {
    pub username: String,
    pub full_name: String,
    pub phone: String,
    pub password: String,
    pub confirm_password: String,
}

#[derive(Debug, FromRow)]
struct LoginUserRow {
    id: i64,
    password_hash: String,
    role: String,
}

pub async fn login_page(
    OptionalAuthUser(current_user): OptionalAuthUser,
    Query(query): Query<LoginQuery>,
) -> Response {
    if let Some(user) = current_user {
        return Redirect::to(user.role.home_path()).into_response();
    }

    let notice = if matches!(query.registered.as_deref(), Some("1") | Some("true")) {
        Some("สมัครสมาชิกสำเร็จแล้ว กรุณาเข้าสู่ระบบด้วยบัญชีของคุณ".to_string())
    } else if matches!(query.logged_out.as_deref(), Some("1") | Some("true")) {
        Some("ออกจากระบบเรียบร้อยแล้ว".to_string())
    } else {
        None
    };

    HtmlTemplate(LoginTemplate {
        current_user: None,
        username: String::new(),
        error: None,
        notice,
    })
    .into_response()
}

pub async fn login_submit(
    State(state): State<AppState>,
    session: Session,
    Form(form): Form<LoginForm>,
) -> Result<Response, AppError> {
    let username = form.username.trim().to_lowercase();
    let password = form.password;

    if username.is_empty() || password.is_empty() {
        return Ok((
            StatusCode::BAD_REQUEST,
            HtmlTemplate(LoginTemplate {
                current_user: None,
                username,
                error: Some("กรุณากรอกชื่อผู้ใช้และรหัสผ่านให้ครบถ้วน".to_string()),
                notice: None,
            }),
        )
            .into_response());
    }

    let user_row = sqlx::query_as::<_, LoginUserRow>(
        r#"
        SELECT id, password_hash, role
        FROM users
        WHERE LOWER(username) = ?
        "#,
    )
    .bind(&username)
    .fetch_optional(&state.db)
    .await?;

    let Some(user_row) = user_row else {
        return Ok((
            StatusCode::UNAUTHORIZED,
            HtmlTemplate(LoginTemplate {
                current_user: None,
                username,
                error: Some("ชื่อผู้ใช้หรือรหัสผ่านไม่ถูกต้อง".to_string()),
                notice: None,
            }),
        )
            .into_response());
    };

    let is_valid = verify_password(password, user_row.password_hash).await?;
    if !is_valid {
        return Ok((
            StatusCode::UNAUTHORIZED,
            HtmlTemplate(LoginTemplate {
                current_user: None,
                username,
                error: Some("ชื่อผู้ใช้หรือรหัสผ่านไม่ถูกต้อง".to_string()),
                notice: None,
            }),
        )
            .into_response());
    }

    let role = Role::try_from(user_row.role.as_str())?;

    session
        .cycle_id()
        .await
        .map_err(|e| AppError::Internal(format!("Failed to cycle session ID: {e}")))?;
    session
        .insert(SESSION_USER_ID_KEY, user_row.id)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to store user session: {e}")))?;

    Ok(Redirect::to(role.home_path()).into_response())
}

pub async fn register_page(OptionalAuthUser(current_user): OptionalAuthUser) -> Response {
    if let Some(user) = current_user {
        return Redirect::to(user.role.home_path()).into_response();
    }

    HtmlTemplate(RegisterTemplate {
        current_user: None,
        username: String::new(),
        full_name: String::new(),
        phone: String::new(),
        error: None,
    })
    .into_response()
}

pub async fn register_submit(
    State(state): State<AppState>,
    Form(form): Form<RegisterForm>,
) -> Result<Response, AppError> {
    let username = form.username.trim().to_lowercase();
    let full_name = form.full_name.trim().to_string();
    let phone = form.phone.trim().to_string();

    let render_error = |msg: &str| {
        (
            StatusCode::BAD_REQUEST,
            HtmlTemplate(RegisterTemplate {
                current_user: None,
                username: username.clone(),
                full_name: full_name.clone(),
                phone: phone.clone(),
                error: Some(msg.to_string()),
            }),
        )
            .into_response()
    };

    if username.len() < 3 || username.len() > 32 {
        return Ok(render_error("ชื่อผู้ใช้ต้องมีความยาวระหว่าง 3 ถึง 32 ตัวอักษร"));
    }

    if !username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Ok(render_error(
            "ชื่อผู้ใช้ต้องประกอบด้วยตัวอักษรภาษาอังกฤษ ตัวเลข _ หรือ - เท่านั้น",
        ));
    }

    if full_name.is_empty() {
        return Ok(render_error("กรุณากรอกชื่อ-นามสกุล"));
    }

    if form.password.len() < 6 {
        return Ok(render_error("รหัสผ่านต้องมีความยาวอย่างน้อย 6 ตัวอักษร"));
    }

    if form.password != form.confirm_password {
        return Ok(render_error("รหัสผ่านและยืนยันรหัสผ่านไม่ตรงกัน"));
    }

    let password_hash = hash_password(form.password).await?;
    let phone_opt = if phone.is_empty() {
        None
    } else {
        Some(phone.clone())
    };

    let insert_result = sqlx::query(
        r#"
        INSERT INTO users (username, password_hash, full_name, phone, role)
        VALUES (?, ?, ?, ?, ?)
        "#,
    )
    .bind(&username)
    .bind(password_hash)
    .bind(&full_name)
    .bind(phone_opt)
    .bind(Role::Patient.as_str())
    .execute(&state.db)
    .await;

    match insert_result {
        Ok(_) => Ok(Redirect::to("/login?registered=1").into_response()),
        Err(sqlx::Error::Database(db_err)) if db_err.is_unique_violation() => {
            Ok(render_error("ชื่อผู้ใช้นี้ถูกใช้งานแล้ว กรุณาเลือกชื่อผู้ใช้อื่น"))
        }
        Err(err) => Err(AppError::Database(err)),
    }
}

pub async fn logout(session: Session, headers: HeaderMap) -> Result<Response, AppError> {
    session
        .flush()
        .await
        .map_err(|e| AppError::Internal(format!("Failed to clear session: {e}")))?;

    let is_htmx = headers
        .get("hx-request")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("true"));

    if is_htmx {
        let mut res = StatusCode::OK.into_response();
        res.headers_mut().insert(
            "HX-Redirect",
            HeaderValue::from_static("/login?logged_out=1"),
        );
        Ok(res)
    } else {
        Ok(Redirect::to("/login?logged_out=1").into_response())
    }
}