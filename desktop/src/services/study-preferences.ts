import { invoke } from "@tauri-apps/api/core";
import type { StudyPreferences } from "../domain/planning/study-preferences";

export function getStudyPreferences(): Promise<StudyPreferences> {
  return invoke<StudyPreferences>("get_study_preferences");
}

export function saveStudyPreferences(input: StudyPreferences): Promise<StudyPreferences> {
  return invoke<StudyPreferences>("save_study_preferences", { input });
}
