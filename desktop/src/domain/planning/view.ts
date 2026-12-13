import type { Task } from "../task";
import { createCalendarPlan } from "./calendar-plan";
import type { StudyPreferences } from "./study-preferences";
import { parseDeadline } from "./task-calendar";
import { analyzeWorkload } from "./workload";

export function createPlanningView(tasks: readonly Task[], today: string, preferences: StudyPreferences) {
  const deadlines = new Map<string, Task[]>();
  const counts = { total: tasks.length, pending: 0, in_progress: 0, completed: 0, overdue: 0 };
  const upcoming: Task[] = [];
  for (const task of tasks) {
    counts[task.status] += 1;
    if (!parseDeadline(task.deadline)) continue;
    const items = deadlines.get(task.deadline);
    if (items) items.push(task);
    else deadlines.set(task.deadline, [task]);

    if (task.status === "completed") continue;
    if (task.deadline < today) counts.overdue += 1;
    else upcoming.push(task);
  }
  upcoming.sort((a, b) => a.deadline.localeCompare(b.deadline) || a.id.localeCompare(b.id));

  return {
    today, preferences, deadlines, counts, upcoming: upcoming.slice(0, 5),
    workload: analyzeWorkload(tasks, today, preferences),
    plan: createCalendarPlan(tasks, today, preferences, "horizon"),
  };
}

export type PlanningView = ReturnType<typeof createPlanningView>;
