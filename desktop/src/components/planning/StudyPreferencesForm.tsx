import { useState, type FormEvent } from "react";
import { maxDailyMinutes, weekdays, type StudyPreferences, type Weekday } from "../../domain/planning/study-preferences";

const weekdayNames: Record<Weekday, string> = {
  monday: "Понедельник",
  tuesday: "Вторник",
  wednesday: "Среда",
  thursday: "Четверг",
  friday: "Пятница",
  saturday: "Суббота",
  sunday: "Воскресенье",
};

export function StudyPreferencesForm({ preferences, saving, onSave }: {
  preferences: StudyPreferences;
  saving: boolean;
  onSave: (input: StudyPreferences) => Promise<string | null>;
}) {
  const [draft, setDraft] = useState<Partial<Record<Weekday, string>>>({});
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const changed = weekdays.some((day) => draft[day] !== undefined && draft[day] !== String(preferences[day]));

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saving || !changed) return;
    const input = { ...preferences };
    for (const day of weekdays) {
      const field = draft[day] ?? String(preferences[day]);
      const value = Number(field);
      if (field.trim() === "" || !Number.isInteger(value) || value < 0 || value > maxDailyMinutes) {
        setError(weekdayNames[day] + ". Введите целое число минут от 0 до 720.");
        const field = event.currentTarget.elements.namedItem(day);
        if (field instanceof HTMLInputElement) field.focus();
        return;
      }
      input[day] = value;
    }
    const message = await onSave(input);
    setError(message);
    if (!message) {
      setDraft({});
      setSaved(true);
    }
  }

  return (
    <form className="task-panel study-panel" noValidate onSubmit={(event) => void submit(event)}>
      <h2>Недельная доступность</h2>
      <p>Укажите минуты для учёбы. Ноль оставляет день свободным.</p>
      <fieldset className="study-fields" disabled={saving} aria-label="Минуты по дням недели">
        {weekdays.map((day) => (
          <label key={day} className="form-field">
            {weekdayNames[day]}
            <input type="number" name={day} min={0} max={maxDailyMinutes} step={1} required
              value={draft[day] ?? preferences[day]}
              onChange={(event) => {
                setDraft({ ...draft, [day]: event.target.value });
                setError(null);
                setSaved(false);
              }} />
          </label>
        ))}
      </fieldset>
      {error && <p className="inline-error" role="alert">{error}</p>}
      {saved && <p role="status">Доступность сохранена.</p>}
      <button type="submit" className="button button--primary" disabled={saving || !changed}>
        {saving ? "Сохраняем…" : "Сохранить доступность"}
      </button>
    </form>
  );
}
