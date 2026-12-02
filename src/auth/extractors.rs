use axum::{
    extract::{FromRef, FromRequestParts},
    http::request::Parts,
};
use sqlx::FromRow;
use tower_sessions::Session;

use crate::{error::AppError, state::AppState};

pub const SESSION_USER_ID_KEY: &str = "user_id";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Patient,
    Staff,
    Admin,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Patient => "patient",
            Role::Staff => "staff",
            Role::Admin => "admin",
        }
    }

    pub fn thai_label(&self) -> &'static str {
        match self {
            Role::Patient => "ผู้ป่วย",
            Role::Staff => "เจ้าหน้าที่",
            Role::Admin => "ผู้ดูแลระบบ",
        }
    }

    pub fn home_path(&self) -> &'static str {
        match self {
            Role::Patient => "/patient",
            Role::Staff => "/staff",
            Role::Admin => "/admin",
        }
    }
}

impl TryFrom<&str> for Role {
    type Error = AppError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "patient" => Ok(Role::Patient),
            "staff" => Ok(Role::Staff),
            "admin" => Ok(Role::Admin),
            other => Err(AppError::Internal(format!("Unknown user role: {other}"))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub full_name: String,
    pub phone: Option<String>,
    pub role: Role,
}

#[derive(Debug, FromRow)]
struct UserRecord {
    id: i64,
    username: String,
    full_name: String,
    phone: Option<String>,
    role: String,
}

pub struct OptionalAuthUser(pub Option<AuthUser>);
pub struct PatientUser(pub AuthUser);
pub struct StaffUser(pub AuthUser);
pub struct AdminUser(pub AuthUser);

fn is_htmx_request(parts: &Parts) -> bool {
    parts
        .headers
        .get("hx-request")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

async fn load_user_from_session(
    session: &Session,
    state: &AppState,
) -> Result<Option<AuthUser>, AppError> {
    let user_id: Option<i64> = session
        .get(SESSION_USER_ID_KEY)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to read session: {e}")))?;

    let Some(user_id) = user_id else {
        return Ok(None);
    };

    let record = sqlx::query_as::<_, UserRecord>(
        r#"
        SELECT id, username, full_name, phone, role
        FROM users
        WHERE id = ?
        "#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;

    let Some(record) = record else {
        // Clear stale session if the user account was removed
        let _ = session.flush().await;
        return Ok(None);
    };

    let role = Role::try_from(record.role.as_str())?;

    Ok(Some(AuthUser {
        id: record.id,
        username: record.username,
        full_name: record.full_name,
        phone: record.phone,
        role,
    }))
}

impl<S> FromRequestParts<S> for OptionalAuthUser
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(|_| AppError::Internal("Session layer is not configured".to_string()))?;
        let app_state = AppState::from_ref(state);
        let user = load_user_from_session(&session, &app_state).await?;
        Ok(OptionalAuthUser(user))
    }
}

impl<S> FromRequestParts<S> for AuthUser
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let is_htmx = is_htmx_request(parts);
        let OptionalAuthUser(user) = OptionalAuthUser::from_request_parts(parts, state).await?;
        user.ok_or(AppError::Unauthorized { is_htmx })
    }
}

impl<S> FromRequestParts<S> for PatientUser
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if user.role == Role::Patient {
            Ok(PatientUser(user))
        } else {
            Err(AppError::Forbidden)
        }
    }
}

impl<S> FromRequestParts<S> for StaffUser
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if matches!(user.role, Role::Staff | Role::Admin) {
            Ok(StaffUser(user))
        } else {
            Err(AppError::Forbidden)
        }
    }
}

impl<S> FromRequestParts<S> for AdminUser
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if user.role == Role::Admin {
            Ok(AdminUser(user))
        } else {
            Err(AppError::Forbidden)
        }
    }
}