import { useState } from "react";
import type { PlanningView } from "../../domain/planning/view";
import { addCalendarDays, calendarDaysBetween } from "../../domain/planning/task-calendar";
import { formatDeadline } from "../../domain/task-display";
import { PlanIssues, PlanSessions } from "./PlanDetails";

const daysPerWeek = 7;

export function PlanningPreview({ view }: { view: PlanningView }) {
  const { today, plan } = view;
  const [offset, setOffset] = useState(0);
  const dayCount = calendarDaysBetween(today, plan.horizonEnd) + 1;
  const maxWeek = Math.floor((dayCount - 1) / daysPerWeek);
  const week = Math.min(offset, maxWeek);
  const start = week * daysPerWeek;
  const dates = Array.from({ length: Math.min(daysPerWeek, dayCount - start) },
    (_, index) => addCalendarDays(today, start + index));
  const first = dates[0];
  const last = dates[dates.length - 1];

  return (
    <>
      <section className="task-panel study-panel" aria-labelledby="study-week">
        <h2 id="study-week">{dayCount < daysPerWeek ? "Расчёт до конца календарного диапазона" : "Учебный план"}</h2>
        <p>Порядок занятий учитывает дедлайны, приоритеты и доступное время.</p>
        <p>Горизонт автоматического расчёта заканчивается <time dateTime={plan.horizonEnd}>{formatDeadline(plan.horizonEnd)}</time>.</p>
        <div className="planner-toolbar">
          <div className="study-controls" role="group" aria-label="Просмотр недель">
            <button type="button" className="icon-button" disabled={week === 0} aria-label="Предыдущая неделя"
              onClick={() => setOffset(week - 1)}><span aria-hidden="true">←</span></button>
            <button type="button" className="button" disabled={week === 0} onClick={() => setOffset(0)}>Текущая неделя</button>
            <button type="button" className="icon-button" disabled={week === maxWeek} aria-label="Следующая неделя"
              onClick={() => setOffset(week + 1)}><span aria-hidden="true">→</span></button>
          </div>
          <p aria-live="polite">
            <time dateTime={first}>{formatDeadline(first)}</time>
            {last !== first && <> — <time dateTime={last}>{formatDeadline(last)}</time></>}
          </p>
        </div>
        <ul className="planner-days" aria-label="План по дням">
          {dates.map((date) => {
            const day = plan.day(date);
            if (!day) return null;
            return (
              <li key={date} className="planner-day">
                <header className="planner-day-header">
                  <time dateTime={date}>{formatDeadline(date)}</time>
                  <span>План {day.totalMinutes} из {day.availableMinutes} мин</span>
                  <span>Свободно {day.freeMinutes} мин</span>
                </header>
                <PlanSessions items={day.tasks} />
              </li>
            );
          })}
        </ul>
      </section>
      <PlanIssues issues={plan.issues} horizonEnd={plan.horizonEnd} showHorizon={false} />
    </>
  );
}
