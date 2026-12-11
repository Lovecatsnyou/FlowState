import type { Task, TaskPriority } from "../task";
import { availableMinutes, defaultPreferences, type StudyPreferences } from "./study-preferences";
import { addCalendarDays, calendarWindowEnd, parseDeadline } from "./task-calendar";
import { defaultEstimatedMinutes } from "./task-estimation";

export type PlanningTask = Pick<Task, "id" | "title" | "deadline" | "estimatedMinutes" | "status" | "priority">;
export type PlanItem = { taskId: string; title: string; minutes: number };
export type PlanIssue = {
  taskId: string;
  title: string;
  reason: "invalid_deadline" | "overdue" | "insufficient_time" | "horizon_exceeded";
  unallocatedMinutes: number;
};

const priority: Record<TaskPriority, number> = { Высокий: 2, Средний: 1, Низкий: 0 };

export const planningHorizonDays = 366;

export function planningHorizonEnd(today: string): string {
  return calendarWindowEnd(today, planningHorizonDays);
}

export function buildStudyPlan(
  tasks: readonly PlanningTask[],
  today: string,
  availability: Readonly<StudyPreferences> = defaultPreferences,
) {
  const horizonEnd = planningHorizonEnd(today);

  const days = new Map<string, PlanItem[]>();
  const issues: PlanIssue[] = [];
  const sorted = tasks.filter((task) => task.status !== "completed").sort((left, right) =>
    left.deadline.localeCompare(right.deadline)
    || priority[right.priority] - priority[left.priority]
    || left.id.localeCompare(right.id),
  );

  const hasStudyTime = Object.values(availability).some((value) => value > 0);
  let date = today;
  let free = availableMinutes(date, availability);

  for (const task of sorted) {
    const { id: taskId, title, deadline, estimatedMinutes } = task;
    let remaining = Number.isFinite(estimatedMinutes) && estimatedMinutes > 0 ? estimatedMinutes : defaultEstimatedMinutes;
    const validDeadline = parseDeadline(deadline);
    if (!validDeadline || deadline < today) {
      issues.push({
        taskId, title, reason: validDeadline ? "overdue" : "invalid_deadline", unallocatedMinutes: remaining,
      });
      continue;
    }

    const beyondHorizon = deadline > horizonEnd;
    const lastDay = beyondHorizon ? horizonEnd : deadline;

    // Даты перед курсором уже заполнены или закрыты. Следующая задача использует текущий остаток.
    while (hasStudyTime && date <= lastDay && remaining > 0) {
      const minutes = Math.min(free, remaining);
      if (minutes > 0) {
        const entries = days.get(date);
        const item = { taskId, title, minutes };
        if (entries) entries.push(item);
        else days.set(date, [item]);
        remaining -= minutes;
        free -= minutes;
      }
      if (!remaining || date === lastDay) break;
      date = addCalendarDays(date, 1);
      free = availableMinutes(date, availability);
    }

    if (remaining > 0) {
      // При полностью закрытой неделе время недоступно и за пределами горизонта.
      const reason = hasStudyTime && beyondHorizon ? "horizon_exceeded" : "insufficient_time";
      issues.push({ taskId, title, reason, unallocatedMinutes: remaining });
    }
  }

  return { days: Array.from(days, ([date, tasks]) => ({ date, tasks })), issues };
}
