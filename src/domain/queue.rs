use chrono::Local;

use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueStatus {
    Waiting,
    Calling,
    Skipped,
    Completed,
    Cancelled,
}

impl QueueStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            QueueStatus::Waiting => "waiting",
            QueueStatus::Calling => "calling",
            QueueStatus::Skipped => "skipped",
            QueueStatus::Completed => "completed",
            QueueStatus::Cancelled => "cancelled",
        }
    }

    pub fn thai_label(self) -> &'static str {
        match self {
            QueueStatus::Waiting => "รอเรียกคิว",
            QueueStatus::Calling => "กำลังเรียกคิว",
            QueueStatus::Skipped => "ข้ามคิวชั่วคราว",
            QueueStatus::Completed => "ตรวจเสร็จสิ้น",
            QueueStatus::Cancelled => "ยกเลิกคิว",
        }
    }

    pub fn badge_class(self) -> &'static str {
        match self {
            QueueStatus::Waiting => "bg-amber-100 text-amber-800 border border-amber-200",
            QueueStatus::Calling => "bg-emerald-100 text-emerald-800 border border-emerald-300",
            QueueStatus::Skipped => "bg-orange-100 text-orange-800 border border-orange-200",
            QueueStatus::Completed => "bg-sky-100 text-sky-800 border border-sky-200",
            QueueStatus::Cancelled => "bg-slate-200 text-slate-600 border border-slate-300",
        }
    }

    /// Strict queue state machine:
    /// - Waiting -> Calling | Cancelled
    /// - Calling -> Completed | Skipped
    /// - Skipped -> Calling (Recall) | Cancelled
    pub fn can_transition_to(self, next: QueueStatus) -> bool {
        matches!(
            (self, next),
            (QueueStatus::Waiting, QueueStatus::Calling)
                | (QueueStatus::Waiting, QueueStatus::Cancelled)
                | (QueueStatus::Calling, QueueStatus::Completed)
                | (QueueStatus::Calling, QueueStatus::Skipped)
                | (QueueStatus::Skipped, QueueStatus::Calling)
                | (QueueStatus::Skipped, QueueStatus::Cancelled)
        )
    }

    pub fn transition_to(self, next: QueueStatus) -> Result<QueueStatus, AppError> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(AppError::BadRequest(format!(
                "ไม่สามารถเปลี่ยนสถานะคิวจาก \"{}\" เป็น \"{}\" ได้",
                self.thai_label(),
                next.thai_label()
            )))
        }
    }
}

impl TryFrom<&str> for QueueStatus {
    type Error = AppError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "waiting" => Ok(QueueStatus::Waiting),
            "calling" => Ok(QueueStatus::Calling),
            "skipped" => Ok(QueueStatus::Skipped),
            "completed" => Ok(QueueStatus::Completed),
            "cancelled" => Ok(QueueStatus::Cancelled),
            other => Err(AppError::Internal(format!("Unknown queue status: {other}"))),
        }
    }
}

pub fn today_local_date() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn format_queue_code(department_code: &str, queue_seq: i64) -> String {
    format!("{department_code}{queue_seq:03}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_transitions_succeed() {
        assert_eq!(
            QueueStatus::Waiting
                .transition_to(QueueStatus::Calling)
                .ok(),
            Some(QueueStatus::Calling)
        );
        assert_eq!(
            QueueStatus::Waiting
                .transition_to(QueueStatus::Cancelled)
                .ok(),
            Some(QueueStatus::Cancelled)
        );
        assert_eq!(
            QueueStatus::Calling
                .transition_to(QueueStatus::Completed)
                .ok(),
            Some(QueueStatus::Completed)
        );
        assert_eq!(
            QueueStatus::Calling
                .transition_to(QueueStatus::Skipped)
                .ok(),
            Some(QueueStatus::Skipped)
        );
        assert_eq!(
            QueueStatus::Skipped
                .transition_to(QueueStatus::Calling)
                .ok(),
            Some(QueueStatus::Calling)
        );
        assert_eq!(
            QueueStatus::Skipped
                .transition_to(QueueStatus::Cancelled)
                .ok(),
            Some(QueueStatus::Cancelled)
        );
    }

    #[test]
    fn invalid_transitions_fail() {
        let invalid_pairs = [
            (QueueStatus::Waiting, QueueStatus::Completed),
            (QueueStatus::Waiting, QueueStatus::Skipped),
            (QueueStatus::Calling, QueueStatus::Waiting),
            (QueueStatus::Calling, QueueStatus::Cancelled),
            (QueueStatus::Skipped, QueueStatus::Completed),
            (QueueStatus::Skipped, QueueStatus::Waiting),
            (QueueStatus::Completed, QueueStatus::Calling),
            (QueueStatus::Completed, QueueStatus::Cancelled),
            (QueueStatus::Cancelled, QueueStatus::Waiting),
            (QueueStatus::Cancelled, QueueStatus::Calling),
        ];

        for (from, to) in invalid_pairs {
            assert!(!from.can_transition_to(to));
            assert!(from.transition_to(to).is_err());
        }
    }

    #[test]
    fn formats_queue_code_with_padding() {
        assert_eq!(format_queue_code("A", 1), "A001");
        assert_eq!(format_queue_code("D", 42), "D042");
        assert_eq!(format_queue_code("P", 1005), "P1005");
    }
}