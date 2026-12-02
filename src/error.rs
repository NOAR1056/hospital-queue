use axum::{
    http::{header::HeaderValue, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
};
use thiserror::Error;

#[allow(dead_code)]
#[derive(Debug, Error)]
pub enum AppError {
    #[error("กรุณาเข้าสู่ระบบก่อนดำเนินการ")]
    Unauthorized { is_htmx: bool },

    #[error("คุณไม่มีสิทธิ์เข้าถึงหน้านี้")]
    Forbidden,

    #[error("{0}")]
    BadRequest(String),

    #[error("{0}")]
    Conflict(String),

    #[error("ไม่พบข้อมูลที่ร้องขอ")]
    NotFound,

    #[error("เกิดข้อผิดพลาดของฐานข้อมูล: {0}")]
    Database(#[from] sqlx::Error),

    #[error("เกิดข้อผิดพลาดภายในระบบ: {0}")]
    Internal(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        match self {
            AppError::Unauthorized { is_htmx } => {
                if is_htmx {
                    let mut res = StatusCode::UNAUTHORIZED.into_response();
                    res.headers_mut()
                        .insert("HX-Redirect", HeaderValue::from_static("/login"));
                    res
                } else {
                    Redirect::to("/login").into_response()
                }
            }
            AppError::Forbidden => (
                StatusCode::FORBIDDEN,
                Html(
                    r#"<!DOCTYPE html>
<html lang="th">
<head><meta charset="UTF-8" /><title>403 ไม่มีสิทธิ์เข้าถึง</title><script src="https://cdn.tailwindcss.com"></script></head>
<body class="min-h-screen bg-slate-50 flex items-center justify-center p-6">
    <div class="max-w-md w-full bg-white rounded-2xl shadow-sm border border-rose-200 p-8 text-center">
        <div class="text-5xl font-bold text-rose-600">403</div>
        <h1 class="text-xl font-bold text-slate-900 mt-3">ไม่มีสิทธิ์เข้าถึงหน้านี้</h1>
        <p class="text-slate-600 text-sm mt-2">บัญชีของคุณไม่ได้รับอนุญาตให้เข้าถึงส่วนงานนี้ กรุณาตรวจสอบสิทธิ์ผู้ใช้งาน</p>
        <a href="/" class="inline-block mt-6 px-5 py-2.5 rounded-lg bg-teal-700 text-white text-sm font-semibold hover:bg-teal-800 transition">กลับหน้าหลัก</a>
    </div>
</body>
</html>"#,
                ),
            )
                .into_response(),
            AppError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg).into_response(),
            AppError::Conflict(msg) => (StatusCode::CONFLICT, msg).into_response(),
            AppError::NotFound => (StatusCode::NOT_FOUND, "404 - ไม่พบข้อมูลที่ร้องขอ").into_response(),
            AppError::Database(err) => {
                tracing::error!("Database error: {err:?}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "เกิดข้อผิดพลาดในการเชื่อมต่อฐานข้อมูล กรุณาลองใหม่อีกครั้ง",
                )
                    .into_response()
            }
            AppError::Internal(msg) => {
                tracing::error!("Internal error: {msg}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "เกิดข้อผิดพลาดภายในระบบ กรุณาลองใหม่อีกครั้ง",
                )
                    .into_response()
            }
        }
    }
}