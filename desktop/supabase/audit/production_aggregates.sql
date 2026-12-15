-- Run only after verifying relations and column types in production_metadata.sql.
-- Run off-peak as the owner. Output contains counts only. Stop on any schema/type error.
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SET LOCAL statement_timeout = '30s';
SET LOCAL lock_timeout = '2s';

WITH task_checks AS (
    SELECT id IS NULL AS missing_id, user_id IS NULL AS missing_owner,
           user_id IS NOT NULL AND NOT EXISTS (SELECT FROM auth.users u WHERE u.id = t.user_id) AS orphan,
           title IS NULL OR subject IS NULL OR title !~ '[^[:space:]]'
               OR subject !~ '[^[:space:]]' AS missing_text,
           octet_length(title) > 4096 OR octet_length(subject) > 4096 AS oversized_text,
           deadline IS NULL OR deadline NOT BETWEEN DATE '0001-01-01' AND DATE '9999-12-31' AS invalid_deadline,
           estimated_minutes IS NULL OR estimated_minutes NOT BETWEEN 1 AND 2147483647 AS invalid_estimate,
           priority IS NULL OR priority NOT IN ('Низкий', 'Средний', 'Высокий') AS invalid_priority,
           status IS NULL OR status NOT IN ('pending', 'in_progress', 'completed') AS invalid_status,
           created_at IS NULL OR created_at NOT BETWEEN
               TIMESTAMPTZ '0001-01-01 00:00:00+00' AND TIMESTAMPTZ '9999-12-31 23:59:59+00' AS invalid_created_at,
           octet_length(jsonb_build_object('title', title, 'subject', subject, 'deadline', deadline,
               'estimatedMinutes', estimated_minutes, 'priority', priority, 'status', status)::text) > 16384
               AS oversized_snapshot
    FROM public.tasks t
), task_totals AS (
    SELECT count(*) AS total,
           count(*) FILTER (WHERE missing_id) AS missing_id,
           count(*) FILTER (WHERE missing_owner) AS missing_owner,
           count(*) FILTER (WHERE orphan) AS orphan,
           count(*) FILTER (WHERE missing_text) AS missing_text,
           count(*) FILTER (WHERE oversized_text) AS oversized_text,
           count(*) FILTER (WHERE invalid_deadline) AS invalid_deadline,
           count(*) FILTER (WHERE invalid_estimate) AS invalid_estimate,
           count(*) FILTER (WHERE invalid_priority) AS invalid_priority,
           count(*) FILTER (WHERE invalid_status) AS invalid_status,
           count(*) FILTER (WHERE invalid_created_at) AS invalid_created_at,
           count(*) FILTER (WHERE oversized_snapshot) AS oversized_snapshot,
           count(*) FILTER (WHERE missing_id OR missing_owner OR orphan OR missing_text OR oversized_text
               OR invalid_deadline OR invalid_estimate OR invalid_priority OR invalid_status
               OR invalid_created_at OR oversized_snapshot) AS incompatible
    FROM task_checks
), prefs_checks AS (
    SELECT user_id IS NULL AS missing_owner,
           user_id IS NOT NULL AND NOT EXISTS (SELECT FROM auth.users u WHERE u.id = p.user_id) AS orphan,
           array_position(ARRAY[monday_minutes, tuesday_minutes, wednesday_minutes, thursday_minutes,
               friday_minutes, saturday_minutes, sunday_minutes], NULL) IS NOT NULL AS missing_day,
           least(monday_minutes, tuesday_minutes, wednesday_minutes, thursday_minutes,
               friday_minutes, saturday_minutes, sunday_minutes) < 0 OR
           greatest(monday_minutes, tuesday_minutes, wednesday_minutes, thursday_minutes,
               friday_minutes, saturday_minutes, sunday_minutes) > 720 AS invalid_minutes
    FROM public.study_preferences p
), prefs_totals AS (
    SELECT count(*) AS total, count(*) FILTER (WHERE missing_owner) AS missing_owner,
           count(*) FILTER (WHERE orphan) AS orphan,
           count(*) FILTER (WHERE missing_day) AS missing_day,
           count(*) FILTER (WHERE invalid_minutes) AS invalid_minutes,
           count(*) FILTER (WHERE missing_owner OR orphan OR missing_day OR invalid_minutes) AS incompatible
    FROM prefs_checks
)
SELECT jsonb_build_object(
    'tasks', (SELECT to_jsonb(t) FROM task_totals t),
    'duplicate_task_ids', (SELECT count(*) FROM (
        SELECT id FROM public.tasks WHERE id IS NOT NULL GROUP BY id HAVING count(*) > 1) duplicates),
    'study_preferences', (SELECT to_jsonb(p) FROM prefs_totals p),
    'duplicate_preferences_owners', (SELECT count(*) FROM (
        SELECT user_id FROM public.study_preferences WHERE user_id IS NOT NULL
        GROUP BY user_id HAVING count(*) > 1) duplicates)) AS flowstate_aggregates;
COMMIT;
