CREATE TABLE local_profile_state (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    guest_profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE RESTRICT,
    active_profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE RESTRICT,
    revision INTEGER NOT NULL DEFAULT 0 CHECK (revision BETWEEN 0 AND 9007199254740991),
    auth_origin TEXT,
    restoration_ticket TEXT,
    restoration_user TEXT,
    CHECK (
        (restoration_ticket IS NULL AND restoration_user IS NULL)
        OR (restoration_ticket IS NOT NULL AND restoration_user IS NOT NULL AND auth_origin IS NOT NULL)
    )
) STRICT;

-- Preserve existing ownership. Ambiguous guest candidates require recovery.
INSERT INTO local_profile_state (singleton, guest_profile_id, active_profile_id)
SELECT 1, id, id FROM profiles
WHERE supabase_user_id IS NULL
AND (SELECT count(*) FROM profiles WHERE supabase_user_id IS NULL) = 1;
