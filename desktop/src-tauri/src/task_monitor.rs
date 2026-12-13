use std::{fs::OpenOptions, io::Write, path::PathBuf, sync::Mutex, time::Duration};

use chrono::{SecondsFormat, Utc};
use serde_json::json;
use uuid::Uuid;

pub(crate) struct TaskMonitor {
    path: PathBuf,
    write_lock: Mutex<()>,
}

impl TaskMonitor {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            write_lock: Mutex::new(()),
        }
    }

    pub(crate) fn record(
        &self,
        operation_id: Uuid,
        duration: Duration,
        error_code: Option<&'static str>,
        storage_code: Option<&'static str>,
    ) {
        let level = match error_code {
            None => "info",
            Some("validation_error") => "warn",
            Some(_) => "error",
        };
        let mut line = json!({
            "timestamp": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
            "level": level,
            "component": "desktop.tasks",
            "operation": "create_task",
            "operation_id": operation_id.to_string(),
            "outcome": if error_code.is_some() { "error" } else { "success" },
            "duration_ms": u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
            "error_code": error_code,
            "storage_code": storage_code,
        })
        .to_string();
        line.push('\n');

        let _guard = match self.write_lock.lock() {
            Ok(guard) => guard,
            Err(_) => {
                eprintln!("Task monitoring log lock unavailable");
                return;
            }
        };
        if OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .is_err()
        {
            eprintln!("Task monitoring log write failed");
        }
    }
}
