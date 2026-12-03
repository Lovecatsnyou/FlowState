CREATE TABLE profiles (
    id TEXT NOT NULL PRIMARY KEY CHECK (
        length(CAST(id AS BLOB)) = 36
        AND id GLOB '????????-????-????-????-????????????'
        AND length(replace(id, '-', '')) = 32
        AND replace(id, '-', '') NOT GLOB '*[^0-9a-f]*'
    ),
    supabase_user_id TEXT UNIQUE CHECK (
        supabase_user_id IS NULL OR (
            length(CAST(supabase_user_id AS BLOB)) = 36
            AND supabase_user_id GLOB '????????-????-????-????-????????????'
            AND length(replace(supabase_user_id, '-', '')) = 32
            AND replace(supabase_user_id, '-', '') NOT GLOB '*[^0-9a-f]*'
        )
    ),
    created_at INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER))
) STRICT;

CREATE TABLE study_preferences (
    profile_id TEXT NOT NULL PRIMARY KEY REFERENCES profiles(id) ON DELETE RESTRICT,
    monday_minutes INTEGER NOT NULL DEFAULT 180 CHECK (monday_minutes BETWEEN 0 AND 720),
    tuesday_minutes INTEGER NOT NULL DEFAULT 180 CHECK (tuesday_minutes BETWEEN 0 AND 720),
    wednesday_minutes INTEGER NOT NULL DEFAULT 180 CHECK (wednesday_minutes BETWEEN 0 AND 720),
    thursday_minutes INTEGER NOT NULL DEFAULT 180 CHECK (thursday_minutes BETWEEN 0 AND 720),
    friday_minutes INTEGER NOT NULL DEFAULT 180 CHECK (friday_minutes BETWEEN 0 AND 720),
    saturday_minutes INTEGER NOT NULL DEFAULT 180 CHECK (saturday_minutes BETWEEN 0 AND 720),
    sunday_minutes INTEGER NOT NULL DEFAULT 180 CHECK (sunday_minutes BETWEEN 0 AND 720)
) STRICT;

CREATE TABLE tasks (
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE RESTRICT,
    id TEXT NOT NULL CHECK (
        length(CAST(id AS BLOB)) = 36
        AND id GLOB '????????-????-????-????-????????????'
        AND length(replace(id, '-', '')) = 32
        AND replace(id, '-', '') NOT GLOB '*[^0-9a-f]*'
    ),
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    subject TEXT NOT NULL CHECK (length(trim(subject)) > 0),
    deadline TEXT NOT NULL CHECK (
        length(CAST(deadline AS BLOB)) = 10
        AND deadline GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
        AND date(deadline, '+0 days') IS deadline
    ),
    estimated_minutes INTEGER NOT NULL CHECK (estimated_minutes BETWEEN 1 AND 2147483647),
    priority TEXT NOT NULL DEFAULT 'Средний'
        CHECK (priority IN ('Низкий', 'Средний', 'Высокий')),
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'in_progress', 'completed')),
    created_at INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    updated_at INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000 AS INTEGER)),
    PRIMARY KEY (profile_id, id)
) STRICT;

CREATE INDEX tasks_by_profile_deadline ON tasks (profile_id, deadline);

-- Generate a UUID v4 for the local guest, including an RFC 9562 variant nibble.
INSERT INTO profiles (id) VALUES (
    lower(
        hex(randomblob(4)) || '-' ||
        hex(randomblob(2)) || '-4' ||
        substr(hex(randomblob(2)), 2) || '-' ||
        substr('89ab', (random() & 3) + 1, 1) ||
        substr(hex(randomblob(2)), 2) || '-' ||
        hex(randomblob(6))
    )
);
INSERT INTO study_preferences (profile_id) SELECT id FROM profiles;
