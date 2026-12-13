import { useMemo } from "react";
import { createPlanningView } from "../domain/planning/view";
import { parseDeadline } from "../domain/planning/task-calendar";
import type { TasksController } from "./useTasks";
import type { StudyPreferencesController } from "./useStudyPreferences";

export function usePlanning(tasks: TasksController, study: StudyPreferencesController, today: string) {
  const { tasks: records } = tasks;
  const { preferences } = study;
  const loading = tasks.loading || study.loading;
  const error = tasks.error ?? study.readError;
  const validDate = !!parseDeadline(today);
  const view = useMemo(() => (
    !error && !loading && validDate && records && preferences
      ? createPlanningView(records, today, preferences)
      : null
  ), [records, preferences, today, validDate, error, loading]);

  function reload() {
    void tasks.reload();
    void study.reload();
  }

  return { view, error, loading, validDate, reload };
}

export type PlanningController = ReturnType<typeof usePlanning>;
