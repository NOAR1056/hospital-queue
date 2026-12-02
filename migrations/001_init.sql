PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    full_name TEXT NOT NULL,
    phone TEXT,
    role TEXT NOT NULL CHECK (role IN ('patient', 'staff', 'admin')),
    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
);

CREATE TABLE IF NOT EXISTS departments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    code TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL UNIQUE,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1))
);

CREATE TABLE IF NOT EXISTS rooms (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    department_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    FOREIGN KEY (department_id) REFERENCES departments(id) ON DELETE CASCADE,
    UNIQUE (department_id, name)
);

CREATE TABLE IF NOT EXISTS queues (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    queue_date TEXT NOT NULL,
    department_id INTEGER NOT NULL,
    patient_id INTEGER NOT NULL,
    room_id INTEGER,
    called_by_staff_id INTEGER,
    queue_seq INTEGER NOT NULL,
    queue_code TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'waiting' CHECK (status IN ('waiting', 'calling', 'skipped', 'completed', 'cancelled')),
    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    called_at TEXT,
    completed_at TEXT,
    FOREIGN KEY (department_id) REFERENCES departments(id) ON DELETE RESTRICT,
    FOREIGN KEY (patient_id) REFERENCES users(id) ON DELETE RESTRICT,
    FOREIGN KEY (room_id) REFERENCES rooms(id) ON DELETE SET NULL,
    FOREIGN KEY (called_by_staff_id) REFERENCES users(id) ON DELETE SET NULL
);

-- 1. Prevent duplicate daily queue numbers within the same department
CREATE UNIQUE INDEX IF NOT EXISTS idx_queues_daily_seq
    ON queues (queue_date, department_id, queue_seq);

-- 2. Enforce 1 active queue ('waiting' or 'calling') per patient per department per day
CREATE UNIQUE INDEX IF NOT EXISTS idx_queues_active_patient_dept
    ON queues (queue_date, department_id, patient_id)
    WHERE status IN ('waiting', 'calling');

-- Supporting indexes for queue lookups and display screens
CREATE INDEX IF NOT EXISTS idx_queues_date_dept_status
    ON queues (queue_date, department_id, status, queue_seq);

CREATE INDEX IF NOT EXISTS idx_queues_patient_date
    ON queues (patient_id, queue_date);