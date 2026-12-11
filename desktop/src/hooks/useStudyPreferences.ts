import { useCallback, useEffect, useRef, useState } from "react";
import type { StudyPreferences } from "../domain/planning/study-preferences";
import { isTaskError } from "../domain/task";
import { describeTaskError } from "../domain/task-display";
import { getStudyPreferences, saveStudyPreferences } from "../services/study-preferences";

export function useStudyPreferences(profileRevision: number, onProfileChange: (revision: number) => void) {
  const [preferences, setPreferences] = useState<StudyPreferences | null>(null);
  const [readError, setReadError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const inFlight = useRef(false);

  const reload = useCallback(async () => {
    if (inFlight.current) return;
    inFlight.current = true;
    setReadError(null);
    setLoading(true);
    try {
      setPreferences(await getStudyPreferences(profileRevision));
    } catch (error) {
      if (isTaskError(error) && error.code === "profile_changed") onProfileChange(profileRevision);
      setReadError(describeTaskError(error));
    } finally {
      inFlight.current = false;
      setLoading(false);
    }
  }, [profileRevision, onProfileChange]);

  useEffect(() => {
    void reload();
  }, [reload]);

  async function save(input: StudyPreferences): Promise<string | null> {
    if (inFlight.current) return "Подождите завершения текущей операции.";
    inFlight.current = true;
    setSaving(true);
    try {
      setPreferences(await saveStudyPreferences(input, profileRevision));
      return null;
    } catch (error) {
      if (isTaskError(error) && error.code === "profile_changed") onProfileChange(profileRevision);
      return isTaskError(error) && error.code === "validation_error"
        ? "Проверьте количество минут для каждого дня."
        : describeTaskError(error);
    } finally {
      inFlight.current = false;
      setSaving(false);
    }
  }

  return { preferences, readError, reload, save, saving, loading };
}

export type StudyPreferencesController = ReturnType<typeof useStudyPreferences>;
