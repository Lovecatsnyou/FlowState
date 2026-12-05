import { buildStudyPlan, planningHorizonEnd, type PlanningTask, type PlanItem } from './planner';
import { availableMinutes, type StudyPreferences } from './study-preferences';
import { parseDeadline } from './task-calendar';

export function createCalendarPlan(tasks: readonly PlanningTask[], today: string, availability: Readonly<StudyPreferences>) {
  const plan = buildStudyPlan(tasks, today, availability);
  const horizonEnd = planningHorizonEnd(today);
  const lastDeadline = tasks.reduce<string | null>((last, task) => {
    const date = task.deadline;
    return task.status !== 'completed' && date && parseDeadline(date) && date >= today && (!last || date > last) ? date : last;
  }, null);
  const byDate = new Map(plan.days.map(day => [day.date, day.tasks]));
  return {
    horizonEnd,
    issues: plan.issues,
    day(date: string): { tasks: readonly PlanItem[]; totalMinutes: number; availableMinutes: number; freeMinutes: number } | null {
      if (!parseDeadline(date) || !lastDeadline || date < today || date > lastDeadline || date > horizonEnd) return null;
      const items = byDate.get(date) ?? [];
      const totalMinutes = items.reduce((sum, item) => sum + item.minutes, 0);
      const limit = availableMinutes(date, availability);
      return { tasks: items, totalMinutes, availableMinutes: limit, freeMinutes: Math.max(0, limit - totalMinutes) };
    },
  };
}
