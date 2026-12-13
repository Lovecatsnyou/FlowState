const millisecondsPerDay = 86_400_000;
const firstCalendarTime = Date.parse("0000-01-01T00:00:00Z");
const lastCalendarTime = Date.parse("9999-12-31T00:00:00Z");

function dateKey(date: Date) {
  return `${String(date.getUTCFullYear()).padStart(4, '0')}-${String(date.getUTCMonth() + 1).padStart(2, '0')}-${String(date.getUTCDate()).padStart(2, '0')}`;
}

// deadline — календарная дата YYYY-MM-DD, а не момент времени в часовом поясе.
export function parseDeadline(value: string): Date | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return null;
  const date = new Date(`${value}T00:00:00Z`);
  return Number.isFinite(date.getTime()) && dateKey(date) === value ? date : null;
}

export function todayKey(date = new Date()) {
  return `${String(date.getFullYear()).padStart(4, '0')}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
}

function calendarTime(value: string) {
  const date = parseDeadline(value);
  if (!date) throw new RangeError("Некорректная календарная дата.");
  return date.getTime();
}

export function addCalendarDays(value: string, offset: number) {
  if (!Number.isSafeInteger(offset)) throw new RangeError("Число дней должно быть целым.");
  const time = calendarTime(value) + offset * millisecondsPerDay;
  if (time < firstCalendarTime || time > lastCalendarTime) {
    throw new RangeError("Дата выходит за поддерживаемый календарный диапазон.");
  }
  return dateKey(new Date(time));
}

export function calendarWindowEnd(start: string, days: number) {
  if (!Number.isSafeInteger(days) || days < 1) throw new RangeError("Период должен содержать хотя бы один день.");
  const end = calendarTime(start) + (days - 1) * millisecondsPerDay;
  return dateKey(new Date(Math.min(end, lastCalendarTime)));
}

export type CalendarMonth = { year: number; month: number };

export function monthForDate(value: string): CalendarMonth {
  const date = new Date(calendarTime(value));
  return { year: date.getUTCFullYear(), month: date.getUTCMonth() };
}

export function monthStart({ year, month }: CalendarMonth): string {
  return `${String(year).padStart(4, "0")}-${String(month + 1).padStart(2, "0")}-01`;
}

export function shiftMonth({ year, month }: CalendarMonth, offset: number): CalendarMonth | null {
  const index = year * 12 + month + offset;
  if (!Number.isSafeInteger(index) || index < 0 || index >= 10_000 * 12) return null;
  return { year: Math.floor(index / 12), month: index % 12 };
}

export function getCalendarDays(month: CalendarMonth) {
  const firstTime = calendarTime(monthStart(month));
  const first = new Date(firstTime);
  const leading = (first.getUTCDay() + 6) % 7;
  const last = new Date(first);
  last.setUTCMonth(month.month + 1, 0);
  const cells = Math.ceil((leading + last.getUTCDate()) / 7) * 7;

  return Array.from({ length: cells }, (_, index) => {
    const time = firstTime + (index - leading) * millisecondsPerDay;
    if (time < firstCalendarTime || time > lastCalendarTime) return null;
    const date = new Date(time);
    return {
      key: dateKey(date),
      number: date.getUTCDate(),
      inMonth: date.getUTCMonth() === month.month,
    };
  });
}

const monthName = new Intl.DateTimeFormat("ru-RU", { month: "long", timeZone: "UTC" });

export function formatCalendarMonth(month: CalendarMonth): string {
  return `${monthName.format(calendarTime(monthStart(month)))} ${String(month.year).padStart(4, "0")}`;
}

export function calendarDaysBetween(start: string, end: string): number {
  return (calendarTime(end) - calendarTime(start)) / millisecondsPerDay;
}
