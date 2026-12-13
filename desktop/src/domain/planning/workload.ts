import type { Task } from '../task';
import { addCalendarDays, calendarWindowEnd, parseDeadline } from './task-calendar';
import { availableMinutes, defaultDailyMinutes, defaultPreferences, type StudyPreferences } from './study-preferences';

export type WorkloadTask = Pick<Task, 'deadline' | 'estimatedMinutes' | 'status'>;
export type WorkloadLevel = 'low' | 'medium' | 'high';
export type WorkloadDay = {
  date: string;
  taskCount: number;
  totalMinutes: number;
  level: WorkloadLevel;
};

export function getWorkloadLevel(minutes: number, available = defaultDailyMinutes): WorkloadLevel {
  if (minutes > available) return 'high';
  if (minutes > available / 2) return 'medium';
  return 'low';
}

export function analyzeWorkload(tasks: readonly WorkloadTask[], today: string, availability: Readonly<StudyPreferences> = defaultPreferences): WorkloadDay[] {
  const end = calendarWindowEnd(today, 7);
  const days: WorkloadDay[] = [];
  for (let date = today; ; date = addCalendarDays(date, 1)) {
    days.push({ date, taskCount: 0, totalMinutes: 0, level: 'low' });
    if (date === end) break;
  }
  const byDate = new Map(days.map((day) => [day.date, day]));

  for (const task of tasks) {
    if (task.status === 'completed' || !task.deadline || !parseDeadline(task.deadline)) continue;
    const day = byDate.get(task.deadline);
    if (!day) continue;

    day.taskCount += 1;
    const minutes = task.estimatedMinutes;
    // Не скрываем задачу из количества, даже если её время нельзя использовать.
    if (typeof minutes === 'number' && Number.isFinite(minutes) && minutes > 0) {
      day.totalMinutes += minutes;
    }
  }

  for (const day of days) day.level = getWorkloadLevel(day.totalMinutes, availableMinutes(day.date, availability));
  return days;
}
