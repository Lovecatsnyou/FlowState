import { buildStudyPlan, planningHorizonEnd, type PlanningTask, type PlanItem } from './planner';
import { availableMinutes, type StudyPreferences } from './study-preferences';
import { parseDeadline } from './task-calendar';

export interface CalendarPlanDay {
  tasks: readonly PlanItem[];
  totalMinutes: number;
  availableMinutes: number;
  freeMinutes: number;
}

export function createCalendarPlan(
  tasks: readonly PlanningTask[],
  today: string,
  availability: Readonly<StudyPreferences>,
  range: "deadlines" | "horizon" = "deadlines",
) {
  const plan = buildStudyPlan(tasks, today, availability);
  const horizonEnd = planningHorizonEnd(today);
  const lastDeadline = range === "horizon" ? horizonEnd : tasks.reduce<string | null>((last, task) => {
    const date = task.deadline;
    return task.status !== 'completed' && date && parseDeadline(date) && date >= today && (!last || date > last) ? date : last;
  }, null);
  const byDate = new Map(plan.days.map(day => [day.date, {
    tasks: day.tasks,
    totalMinutes: day.tasks.reduce((sum, item) => sum + item.minutes, 0),
  }]));
  return {
    horizonEnd,
    issues: plan.issues,
    day(date: string): CalendarPlanDay | null {
      if (!parseDeadline(date) || !lastDeadline || date < today || date > lastDeadline || date > horizonEnd) return null;
      const { tasks, totalMinutes } = byDate.get(date) ?? { tasks: [], totalMinutes: 0 };
      const limit = availableMinutes(date, availability);
      return { tasks, totalMinutes, availableMinutes: limit, freeMinutes: Math.max(0, limit - totalMinutes) };
    },
  };
}
