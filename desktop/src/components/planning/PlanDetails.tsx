import { useState, type ReactNode } from "react";
import type { CalendarPlanDay } from "../../domain/planning/calendar-plan";
import type { PlanIssue, PlanItem } from "../../domain/planning/planner";
import { formatDeadline } from "../../domain/task-display";

const issueLabels: Record<PlanIssue["reason"], string> = {
  invalid_deadline: "Некорректный дедлайн",
  overdue: "Дедлайн прошёл",
  insufficient_time: "Не хватает доступного времени",
  horizon_exceeded: "За пределами горизонта планирования",
};

const pageSize = 12;

export function PagedList<T>({ items, renderItem, label }: {
  items: readonly T[];
  renderItem: (item: T) => ReactNode;
  label: string;
}) {
  const [offset, setOffset] = useState(0);
  const start = Math.min(offset, Math.max(0, Math.ceil(items.length / pageSize) - 1) * pageSize);
  return (
    <>
      <ul className="study-items" aria-label={label}>{items.slice(start, start + pageSize).map(renderItem)}</ul>
      {items.length > pageSize && (
        <div className="study-controls">
          <button type="button" className="button" disabled={start === 0} onClick={() => setOffset(start - pageSize)}>Назад</button>
          <span aria-live="polite">{start + 1}–{Math.min(start + pageSize, items.length)} из {items.length}</span>
          <button type="button" className="button" disabled={start + pageSize >= items.length}
            onClick={() => setOffset(start + pageSize)}>Далее</button>
        </div>
      )}
    </>
  );
}

export function PlanTotals({ day }: { day: CalendarPlanDay }) {
  return (
    <dl className="plan-totals" aria-label="Запланированное и доступное время">
      <div><dt>Запланировано</dt><dd>{day.totalMinutes} мин</dd></div>
      <div><dt>Доступно</dt><dd>{day.availableMinutes} мин</dd></div>
      <div><dt>Свободно</dt><dd>{day.freeMinutes} мин</dd></div>
    </dl>
  );
}

export function PlanSessions({ items }: { items: readonly PlanItem[] }) {
  return items.length === 0 ? <p className="study-muted">Занятий нет.</p> : (
    <PagedList label="Запланированные занятия" items={items} renderItem={(item) => (
      <li key={item.taskId}><strong>{item.title}</strong><span>{item.minutes} мин</span></li>
    )} />
  );
}

export function PlanIssues({ issues, horizonEnd, showHorizon = true }: {
  issues: readonly PlanIssue[];
  horizonEnd: string;
  showHorizon?: boolean;
}) {
  return (
    <section className="task-panel study-panel">
      <h2>Нераспределённое время</h2>
      {showHorizon && issues.some((issue) => issue.reason === "horizon_exceeded") && (
        <p role="status">Горизонт автоматического расчёта заканчивается <time dateTime={horizonEnd}>{formatDeadline(horizonEnd)}</time>.
          {" "}Нераспределённые минуты остаются в оценке задачи.</p>
      )}
      {issues.length === 0 ? <p>Нераспределённых минут нет.</p> : (
        <PagedList label="Нераспределённые задачи" items={issues} renderItem={(issue) => (
          <li key={issue.taskId}><strong>{issue.title}</strong>
            <span>{issueLabels[issue.reason]} · {issue.unallocatedMinutes} мин</span></li>
        )} />
      )}
    </section>
  );
}
