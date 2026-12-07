CREATE TABLE sync_device (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    id TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE sync_profiles (
    profile_id TEXT NOT NULL PRIMARY KEY REFERENCES profiles(id) ON DELETE RESTRICT,
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    consent_revision INTEGER NOT NULL DEFAULT 0,
    cursor INTEGER NOT NULL DEFAULT 0 CHECK (cursor >= 0),
    pull_pending INTEGER NOT NULL DEFAULT 1 CHECK (pull_pending IN (0, 1)),
    data_revision INTEGER NOT NULL DEFAULT 0,
    last_success INTEGER
) STRICT;

CREATE TABLE sync_shadow (
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE RESTRICT,
    entity_kind TEXT NOT NULL CHECK (entity_kind IN ('task', 'preferences')),
    entity_id TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    snapshot TEXT NOT NULL CHECK (json_valid(snapshot)),
    PRIMARY KEY (profile_id, entity_kind, entity_id)
) STRICT;

CREATE TABLE sync_outbox (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    operation_id TEXT NOT NULL UNIQUE,
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE RESTRICT,
    entity_kind TEXT NOT NULL CHECK (entity_kind IN ('task', 'preferences')),
    entity_id TEXT NOT NULL,
    base_version INTEGER NOT NULL DEFAULT 0 CHECK (base_version >= 0),
    base_snapshot TEXT NOT NULL DEFAULT 'null' CHECK (json_valid(base_snapshot)),
    desired TEXT NOT NULL CHECK (json_valid(desired)),
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'sending')),
    UNIQUE (profile_id, entity_kind, entity_id, state)
) STRICT;

CREATE INDEX sync_outbox_by_profile ON sync_outbox (profile_id, sequence);

CREATE TABLE sync_conflicts (
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE RESTRICT,
    entity_kind TEXT NOT NULL CHECK (entity_kind IN ('task', 'preferences')),
    entity_id TEXT NOT NULL,
    conflict_id TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('changed', 'deleted', 'incompatible', 'rejected')),
    base_snapshot TEXT NOT NULL CHECK (json_valid(base_snapshot)),
    local_snapshot TEXT NOT NULL CHECK (json_valid(local_snapshot)),
    PRIMARY KEY (profile_id, entity_kind, entity_id)
) STRICT;

INSERT INTO sync_device (singleton, id) VALUES (1, lower(
    hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
    substr(hex(randomblob(2)), 2) || '-' || substr('89ab', (random() & 3) + 1, 1) ||
    substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6))
));

-- Preserve local records awaiting the first approved exchange. Schema 2 did
-- not track writes to preferences, so seed only values distinguishable from defaults.
INSERT INTO sync_outbox (operation_id, profile_id, entity_kind, entity_id, desired)
SELECT lower(
    hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
    substr(hex(randomblob(2)), 2) || '-' || substr('89ab', (random() & 3) + 1, 1) ||
    substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6))
), profile_id, entity_kind, entity_id, desired
FROM (
    SELECT profile_id, 'task' AS entity_kind, id AS entity_id,
        json_object('title', title, 'subject', subject, 'deadline', deadline,
            'estimatedMinutes', estimated_minutes, 'priority', priority, 'status', status) AS desired
    FROM tasks
    UNION ALL
    SELECT profile_id, 'preferences', 'weekly',
        json_object('monday', monday_minutes, 'tuesday', tuesday_minutes,
            'wednesday', wednesday_minutes, 'thursday', thursday_minutes,
            'friday', friday_minutes, 'saturday', saturday_minutes, 'sunday', sunday_minutes)
    FROM study_preferences
    WHERE monday_minutes <> 180 OR tuesday_minutes <> 180 OR wednesday_minutes <> 180
        OR thursday_minutes <> 180 OR friday_minutes <> 180 OR saturday_minutes <> 180
        OR sunday_minutes <> 180
);
