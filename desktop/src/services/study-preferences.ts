import { invokeForProfile } from "./profile";
import type { StudyPreferences } from "../domain/planning/study-preferences";

export function getStudyPreferences(profileRevision = 0): Promise<StudyPreferences> {
  return invokeForProfile<StudyPreferences>("get_study_preferences", profileRevision);
}

export function saveStudyPreferences(input: StudyPreferences, profileRevision = 0): Promise<StudyPreferences> {
  return invokeForProfile<StudyPreferences>("save_study_preferences", profileRevision, { input });
}
