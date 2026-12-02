use anyhow::{Context, Result};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHasher, SaltString},
    Argon2,
};
use sqlx::SqlitePool;

pub async fn seed_initial_data(pool: &SqlitePool) -> Result<()> {
    seed_admin_user(pool).await?;
    seed_departments_and_rooms(pool).await?;
    Ok(())
}

async fn seed_admin_user(pool: &SqlitePool) -> Result<()> {
    let admin_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'admin'")
        .fetch_one(pool)
        .await
        .context("Failed to check existing admin users")?;

    if admin_count > 0 {
        return Ok(());
    }

    let salt = SaltString::generate(&mut OsRng);
    let password_hash = Argon2::default()
        .hash_password(b"admin1234", &salt)
        .map_err(|e| anyhow::anyhow!("Failed to hash default admin password: {e}"))?
        .to_string();

    sqlx::query(
        r#"
        INSERT OR IGNORE INTO users (username, password_hash, full_name, phone, role)
        VALUES (?, ?, ?, ?, 'admin')
        "#,
    )
    .bind("admin")
    .bind(password_hash)
    .bind("ผู้ดูแลระบบหลัก")
    .bind("02-000-0000")
    .execute(pool)
    .await
    .context("Failed to insert default admin user")?;

    tracing::info!("Seeded default admin account (username: admin)");
    Ok(())
}

async fn seed_departments_and_rooms(pool: &SqlitePool) -> Result<()> {
    let dept_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM departments")
        .fetch_one(pool)
        .await
        .context("Failed to count departments")?;

    if dept_count > 0 {
        return Ok(());
    }

    let mut tx = pool.begin().await?;

    let departments = [
        ("A", "อายุรกรรม", ["ห้องตรวจอายุรกรรม 1", "ห้องตรวจอายุรกรรม 2"]),
        ("D", "ทันตกรรม", ["ห้องทันตกรรม 1", "ห้องทันตกรรม 2"]),
        ("P", "กุมารเวช", ["ห้องตรวจกุมารเวช 1", "ห้องตรวจกุมารเวช 2"]),
    ];

    for (code, name, rooms) in departments {
        let dept_id: i64 = sqlx::query_scalar(
            r#"
            INSERT INTO departments (code, name, is_active)
            VALUES (?, ?, 1)
            RETURNING id
            "#,
        )
        .bind(code)
        .bind(name)
        .fetch_one(&mut *tx)
        .await
        .with_context(|| format!("Failed to seed department {code} - {name}"))?;

        for room_name in rooms {
            sqlx::query(
                r#"
                INSERT INTO rooms (department_id, name, is_active)
                VALUES (?, ?, 1)
                "#,
            )
            .bind(dept_id)
            .bind(room_name)
            .execute(&mut *tx)
            .await
            .with_context(|| format!("Failed to seed room {room_name}"))?;
        }
    }

    tx.commit().await?;
    tracing::info!("Seeded default Thai departments (A, D, P) and examination rooms");
    Ok(())
}