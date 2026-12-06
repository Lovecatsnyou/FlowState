import type { PlanningView } from "../../domain/planning/view";
import { formatDeadline } from "../../domain/task-display";
import { availableMinutes } from "../../domain/planning/study-preferences";
import type { WorkloadLevel } from "../../domain/planning/workload";
import { PlanIssues } from "./PlanDetails";

const levelLabels: Record<WorkloadLevel, string> = { low: "Низкая", medium: "Средняя", high: "Высокая" };
export function PlanningPreview({ view }: { view: PlanningView }) {
  const { workload, plan, preferences } = view;

  return (
    <>
      <section className="task-panel study-panel" aria-labelledby="study-week">
        <h2 id="study-week">{workload.length === 7 ? "Расчёт на семь дней" : "Расчёт до конца календарного диапазона"}</h2>
        <p>Нагрузка учитывает задачи по дедлайнам. План распределяет работу по доступному времени.</p>
        <ul className="study-days" aria-label="Нагрузка и план по дням">
          {workload.map((day) => {
            const scheduled = plan.day(day.date);
            return (
              <li key={day.date} className="study-day">
                <time dateTime={day.date}>{formatDeadline(day.date)}</time>
                <span>Нагрузка {levelLabels[day.level].toLowerCase()} · {day.totalMinutes} мин · задач {day.taskCount}</span>
                {scheduled?.tasks.length ? (
                  <details>
                    <summary>План {scheduled.totalMinutes} из {scheduled.availableMinutes} мин</summary>
                    <ul>{scheduled.tasks.map((item) => <li key={item.taskId}>{item.title} · {item.minutes} мин</li>)}</ul>
                  </details>
                ) : <span>План 0 из {availableMinutes(day.date, preferences)} мин</span>}
              </li>
            );
          })}
        </ul>
      </section>
      {plan.issues.length > 0 && <PlanIssues issues={plan.issues} horizonEnd={plan.horizonEnd} />}
    </>
  );
}
