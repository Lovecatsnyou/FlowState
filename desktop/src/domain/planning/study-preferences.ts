import { parseDeadline } from './task-calendar';

export const weekdays = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday'] as const;
export type Weekday = (typeof weekdays)[number];
export type StudyPreferences = Record<Weekday, number>;
export const maxDailyMinutes = 720;
export const defaultDailyMinutes = 180;
export const defaultPreferences: Readonly<StudyPreferences> = Object.freeze({
  monday: defaultDailyMinutes,
  tuesday: defaultDailyMinutes,
  wednesday: defaultDailyMinutes,
  thursday: defaultDailyMinutes,
  friday: defaultDailyMinutes,
  saturday: defaultDailyMinutes,
  sunday: defaultDailyMinutes,
});

export function availableMinutes(date: string, preferences: Readonly<StudyPreferences> = defaultPreferences): number {
  const parsed = parseDeadline(date);
  return parsed ? preferences[weekdays[(parsed.getUTCDay() + 6) % 7]] : 0;
}
