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

export function addCalendarDays(value: string, offset: number) {
  const date = parseDeadline(value);
  if (!date) throw new Error('Некорректная календарная дата.');
  date.setUTCDate(date.getUTCDate() + offset);
  return dateKey(date);
}
