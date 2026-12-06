import { availableMinutes, type StudyPreferences } from "../../domain/planning/study-preferences";
import type { WorkloadDay, WorkloadLevel } from "../../domain/planning/workload";
import { formatDeadline } from "../../domain/task-display";

const labels: Record<WorkloadLevel, string> = {
  low: "Низкая", medium: "Средняя", high: "Высокая",
};

export function WorkloadOverview({ days, preferences }: { days: readonly WorkloadDay[]; preferences: StudyPreferences }) {
  return (
    <section className="task-panel study-panel">
      <h2>Учебная нагрузка</h2>
      <p>Активные задачи по дедлайнам на ближайшие дни.</p>
      <ul className="workload-days" aria-label="Нагрузка по дедлайнам">
        {days.map((day) => {
          const limit = availableMinutes(day.date, preferences);
          const scale = Math.max(1, limit);
          return (
            <li key={day.date} data-level={day.level} className="workload-day">
              <time dateTime={day.date}>{formatDeadline(day.date)}</time>
              <span>{day.taskCount} задач</span>
              <span>{day.totalMinutes} / {limit} мин</span>
              <strong>{labels[day.level]}</strong>
              <meter aria-hidden="true" min={0} max={scale} value={Math.min(scale, day.totalMinutes)} />
            </li>
          );
        })}
      </ul>
    </section>
  );
}
