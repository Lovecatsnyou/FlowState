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
