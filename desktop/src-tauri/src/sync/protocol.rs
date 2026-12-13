use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{domain::task::CreateTaskInput, repositories::study_preferences::StudyPreferences};

use super::SyncError;

pub(super) const VERSION: i32 = 1;
pub(super) const PAGE_SIZE: usize = 32;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Task,
    Preferences,
}

impl Kind {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Preferences => "preferences",
        }
    }

    pub(super) fn from_storage(kind: &str) -> rusqlite::Result<Self> {
        match kind {
            "task" => Ok(Self::Task),
            "preferences" => Ok(Self::Preferences),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    }

    fn accepts_id(self, id: &str) -> bool {
        match self {
            Self::Task => Uuid::try_parse(id).is_ok_and(|value| value.to_string() == id),
            Self::Preferences => id == "weekly",
        }
    }

    fn accepts_data(self, data: &Value) -> bool {
        if data.is_null() {
            return true;
        }
        match self {
            Self::Task => serde_json::from_value::<CreateTaskInput>(data.clone())
                .is_ok_and(|task| task.validate().is_ok()),
            Self::Preferences => serde_json::from_value::<StudyPreferences>(data.clone())
                .is_ok_and(|week| week.valid()),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Change {
    pub(super) version: i64,
    pub(super) kind: Kind,
    pub(super) entity_id: String,
    pub(super) data: Value,
    pub(super) incompatible: bool,
    pub(super) created_at: Option<i64>,
    pub(super) changed_at: i64,
}

impl Change {
    pub(super) fn validate(&self) -> Result<(), SyncError> {
        if self.version <= 0
            || !self.kind.accepts_id(&self.entity_id)
            || (self.kind == Kind::Task && !self.data.is_null() && self.created_at.is_none())
            || (self.incompatible && !self.data.is_null())
            || !self.kind.accepts_data(&self.data)
        {
            return Err(SyncError::Protocol);
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Operation {
    pub(super) protocol: i32,
    pub(super) device_id: String,
    pub(super) operation_id: String,
    pub(super) kind: Kind,
    pub(super) entity_id: String,
    pub(super) base_version: i64,
    pub(super) data: Value,
}

#[derive(Deserialize)]
pub(super) struct Page {
    protocol: i32,
    outcome: String,
    cursor: Option<i64>,
    highwater: Option<i64>,
    changes: Option<Vec<Change>>,
}

pub(super) struct ValidPage {
    pub(super) cursor: i64,
    pub(super) complete: bool,
    pub(super) changes: Vec<Change>,
}

impl Page {
    pub(super) fn validate(self, after: i64) -> Result<ValidPage, SyncError> {
        if self.protocol != VERSION
            || matches!(self.outcome.as_str(), "cursor_invalid" | "incompatible")
        {
            return Err(SyncError::Incompatible);
        }
        let (Some(cursor), Some(highwater), Some(changes)) =
            (self.cursor, self.highwater, self.changes)
        else {
            return Err(SyncError::Protocol);
        };
        if self.outcome != "ok" || changes.len() > PAGE_SIZE || highwater < cursor {
            return Err(SyncError::Protocol);
        }
        let mut last = after;
        for change in &changes {
            change.validate()?;
            if last.checked_add(1) != Some(change.version) {
                return Err(SyncError::Protocol);
            }
            last = change.version;
        }
        if last != cursor || (cursor < highwater && changes.is_empty()) {
            return Err(SyncError::Protocol);
        }
        Ok(ValidPage {
            cursor,
            complete: cursor == highwater,
            changes,
        })
    }
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum PushOutcome {
    Applied,
    Conflict,
    Rejected,
    OperationReused,
    Incompatible,
}

#[derive(Deserialize)]
pub(super) struct PushResult {
    protocol: i32,
    pub(super) outcome: PushOutcome,
    pub(super) change: Option<Change>,
}

impl PushResult {
    pub(super) fn validate(&self, operation: &Operation) -> Result<(), SyncError> {
        if self.protocol != VERSION || self.outcome == PushOutcome::Incompatible {
            return Err(SyncError::Incompatible);
        }
        if self.outcome == PushOutcome::OperationReused {
            return Err(SyncError::Protocol);
        }
        if let Some(change) = &self.change {
            change.validate()?;
            if change.kind != operation.kind || change.entity_id != operation.entity_id {
                return Err(SyncError::Protocol);
            }
        }
        if self.outcome == PushOutcome::Applied
            && self.change.as_ref().map_or_else(
                || !operation.data.is_null() || operation.base_version != 0,
                |change| change.incompatible || change.data != operation.data,
            )
        {
            return Err(SyncError::Protocol);
        }
        Ok(())
    }
}
