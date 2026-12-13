CREATE TABLE notification_settings (
    profile_id TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE RESTRICT,
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    deadlines INTEGER NOT NULL CHECK (deadlines IN (0, 1)),
    lead_days INTEGER NOT NULL CHECK (lead_days IN (0, 1, 3, 7)),
    overdue INTEGER NOT NULL CHECK (overdue IN (0, 1)),
    daily_plan INTEGER NOT NULL CHECK (daily_plan IN (0, 1)),
    daily_time TEXT NOT NULL CHECK (
        daily_time GLOB '[0-2][0-9]:[0-5][0-9]' AND substr(daily_time, 1, 2) <= '23'
    ),
    workload INTEGER NOT NULL CHECK (workload IN (0, 1)),
    show_titles INTEGER NOT NULL CHECK (show_titles IN (0, 1))
) STRICT;

CREATE TABLE notification_inputs (
    profile_id TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE RESTRICT,
    revision INTEGER NOT NULL CHECK (revision BETWEEN 1 AND 9007199254740991)
) STRICT;

CREATE TABLE notification_history (
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE RESTRICT,
    local_day TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('deadline', 'overdue', 'plan', 'workload')),
    task_id TEXT NOT NULL DEFAULT '',
    deadline TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (profile_id, local_day, kind, task_id, deadline)
) STRICT;

CREATE TABLE notification_retention (
    profile_id TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE RESTRICT,
    closed_through TEXT NOT NULL
) STRICT;

-- Both local CRUD and incoming synchronization write the same source tables.
CREATE TRIGGER notification_task_insert AFTER INSERT ON tasks BEGIN
    INSERT INTO notification_inputs (profile_id, revision) VALUES (NEW.profile_id, 1)
    ON CONFLICT (profile_id) DO UPDATE SET revision = revision + 1;
END;
CREATE TRIGGER notification_task_delete AFTER DELETE ON tasks BEGIN
    INSERT INTO notification_inputs (profile_id, revision) VALUES (OLD.profile_id, 1)
    ON CONFLICT (profile_id) DO UPDATE SET revision = revision + 1;
END;
CREATE TRIGGER notification_task_update
AFTER UPDATE OF title, subject, deadline, estimated_minutes, priority, status ON tasks
WHEN (OLD.title, OLD.subject, OLD.deadline, OLD.estimated_minutes, OLD.priority, OLD.status)
    IS DISTINCT FROM
    (NEW.title, NEW.subject, NEW.deadline, NEW.estimated_minutes, NEW.priority, NEW.status)
BEGIN
    INSERT INTO notification_inputs (profile_id, revision) VALUES (NEW.profile_id, 1)
    ON CONFLICT (profile_id) DO UPDATE SET revision = revision + 1;
END;
CREATE TRIGGER notification_availability_update AFTER UPDATE ON study_preferences
WHEN (OLD.monday_minutes, OLD.tuesday_minutes, OLD.wednesday_minutes, OLD.thursday_minutes,
      OLD.friday_minutes, OLD.saturday_minutes, OLD.sunday_minutes)
    IS DISTINCT FROM
    (NEW.monday_minutes, NEW.tuesday_minutes, NEW.wednesday_minutes, NEW.thursday_minutes,
     NEW.friday_minutes, NEW.saturday_minutes, NEW.sunday_minutes)
BEGIN
    INSERT INTO notification_inputs (profile_id, revision) VALUES (NEW.profile_id, 1)
    ON CONFLICT (profile_id) DO UPDATE SET revision = revision + 1;
END;
