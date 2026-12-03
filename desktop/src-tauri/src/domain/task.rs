use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TaskStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
}

impl TaskStatus {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
        }
    }

    pub(crate) fn from_storage(value: &str) -> Option<Self> {
        [Self::Pending, Self::InProgress, Self::Completed]
            .into_iter()
            .find(|status| status.as_str() == value)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TaskPriority {
    #[serde(rename = "Низкий")]
    Low,
    #[default]
    #[serde(rename = "Средний")]
    Medium,
    #[serde(rename = "Высокий")]
    High,
}

impl TaskPriority {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Low => "Низкий",
            Self::Medium => "Средний",
            Self::High => "Высокий",
        }
    }

    pub(crate) fn from_storage(value: &str) -> Option<Self> {
        [Self::Low, Self::Medium, Self::High]
            .into_iter()
            .find(|priority| priority.as_str() == value)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Task {
    pub(crate) id: String,
    #[serde(skip_serializing)]
    pub(crate) profile_id: String,
    pub(crate) title: String,
    pub(crate) subject: String,
    pub(crate) deadline: String,
    pub(crate) estimated_minutes: i32,
    pub(crate) priority: TaskPriority,
    pub(crate) status: TaskStatus,
    pub(crate) created_at: i64,
    pub(crate) updated_at: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CreateTaskInput {
    pub(crate) title: String,
    pub(crate) subject: String,
    pub(crate) deadline: String,
    pub(crate) estimated_minutes: i32,
    #[serde(default)]
    pub(crate) priority: TaskPriority,
    #[serde(default)]
    pub(crate) status: TaskStatus,
}

impl CreateTaskInput {
    pub(crate) fn validate(mut self) -> Result<Self, ValidationError> {
        self.title = required_text(self.title, "title")?;
        self.subject = required_text(self.subject, "subject")?;
        validate_deadline(&self.deadline)?;
        validate_minutes(self.estimated_minutes)?;
        Ok(self)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct UpdateTaskInput {
    #[serde(default, deserialize_with = "present")]
    pub(crate) title: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(crate) subject: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(crate) deadline: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(crate) estimated_minutes: Option<i32>,
    #[serde(default, deserialize_with = "present")]
    pub(crate) priority: Option<TaskPriority>,
    #[serde(default, deserialize_with = "present")]
    pub(crate) status: Option<TaskStatus>,
}

impl UpdateTaskInput {
    pub(crate) fn validate(mut self) -> Result<Self, ValidationError> {
        if self.title.is_none()
            && self.subject.is_none()
            && self.deadline.is_none()
            && self.estimated_minutes.is_none()
            && self.priority.is_none()
            && self.status.is_none()
        {
            return Err(ValidationError("input"));
        }
        self.title = self
            .title
            .map(|title| required_text(title, "title"))
            .transpose()?;
        self.subject = self
            .subject
            .map(|subject| required_text(subject, "subject"))
            .transpose()?;
        if let Some(deadline) = &self.deadline {
            validate_deadline(deadline)?;
        }
        if let Some(minutes) = self.estimated_minutes {
            validate_minutes(minutes)?;
        }
        Ok(self)
    }
}

// An omitted patch field preserves the stored value. Explicit null is invalid.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    value: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(value).map(Some)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ValidationError(pub(crate) &'static str);

pub(crate) fn parse_task_id(value: &str) -> Result<Uuid, ValidationError> {
    let id = Uuid::try_parse(value).map_err(|_| ValidationError("id"))?;
    if id.hyphenated().to_string().eq_ignore_ascii_case(value) {
        Ok(id)
    } else {
        Err(ValidationError("id"))
    }
}

fn required_text(value: String, field: &'static str) -> Result<String, ValidationError> {
    let value = value.trim();
    if value.is_empty() || value.contains('\0') {
        return Err(ValidationError(field));
    }

    Ok(value.to_owned())
}

fn validate_minutes(minutes: i32) -> Result<(), ValidationError> {
    if minutes < 1 {
        return Err(ValidationError("estimatedMinutes"));
    }
    Ok(())
}

fn validate_deadline(value: &str) -> Result<(), ValidationError> {
    let invalid = ValidationError("deadline");
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || ![&bytes[..4], &bytes[5..7], &bytes[8..]]
            .into_iter()
            .flatten()
            .all(u8::is_ascii_digit)
    {
        return Err(invalid);
    }

    let year = value[..4].parse::<u16>().map_err(|_| invalid)?;
    let month = value[5..7].parse::<u8>().map_err(|_| invalid)?;
    let day = value[8..].parse::<u8>().map_err(|_| invalid)?;
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let last_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(invalid),
    };
    if (1..=last_day).contains(&day) {
        Ok(())
    } else {
        Err(invalid)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn validates_leap_years_and_exact_calendar_date_format() {
        for valid in ["2028-02-29", "2000-02-29", "0000-02-29", "2026-01-01"] {
            assert_eq!(validate_deadline(valid), Ok(()), "{valid}");
        }
        for invalid in [
            "1900-02-29",
            "2026-02-29",
            "2026-04-31",
            "2026-01-00",
            "2026-13-01",
            "2026-2-01",
            " 2026-02-01",
            "2026-02-01T00:00:00Z",
            "２０２６-０２-０１",
        ] {
            assert_eq!(
                validate_deadline(invalid),
                Err(ValidationError("deadline")),
                "{invalid}"
            );
        }
    }

    #[test]
    fn normalizes_text_and_rejects_empty_or_nul_values() {
        assert_eq!(
            required_text("  Задание \t".into(), "title").unwrap(),
            "Задание"
        );
        assert_eq!(
            required_text("\t ".into(), "title"),
            Err(ValidationError("title"))
        );
        assert_eq!(
            required_text(" ".into(), "subject"),
            Err(ValidationError("subject"))
        );
        assert_eq!(
            required_text("before\0after".into(), "title"),
            Err(ValidationError("title"))
        );
    }

    #[test]
    fn validates_positive_minutes_and_rejects_non_integer_or_out_of_range_json() {
        assert_eq!(validate_minutes(i32::MAX), Ok(()));
        assert_eq!(
            validate_minutes(0),
            Err(ValidationError("estimatedMinutes"))
        );
        assert_eq!(
            validate_minutes(-1),
            Err(ValidationError("estimatedMinutes"))
        );
        for value in [json!(0.5), json!(2147483648_i64), json!("60")] {
            assert!(
                serde_json::from_value::<UpdateTaskInput>(json!({"estimatedMinutes":value}))
                    .is_err()
            );
        }
    }

    #[test]
    fn rejects_unknown_enum_values_and_unsettable_patch_fields() {
        for input in [
            json!({"status":"finished"}),
            json!({"priority":"urgent"}),
            json!({"title":null}),
            json!({"profileId":"someone-else"}),
            json!({"createdAt":0}),
        ] {
            assert!(serde_json::from_value::<UpdateTaskInput>(input).is_err());
        }
        assert_eq!(
            UpdateTaskInput::default().validate().unwrap_err(),
            ValidationError("input")
        );
    }

    #[test]
    fn requires_hyphenated_uuid_and_normalizes_case() {
        let canonical = "46b2d42c-66dc-4e4b-ac5f-743481333732";
        assert_eq!(
            parse_task_id(&canonical.to_uppercase())
                .unwrap()
                .to_string(),
            canonical
        );
        for invalid in [
            "bogus",
            "46b2d42c66dc4e4bac5f743481333732",
            "{46b2d42c-66dc-4e4b-ac5f-743481333732}",
        ] {
            assert_eq!(parse_task_id(invalid), Err(ValidationError("id")));
        }
    }
}
