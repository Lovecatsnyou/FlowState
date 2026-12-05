import { useMemo } from "react";
import { createCalendarPlan } from "../../domain/planning/calendar-plan";
import type { PlanIssue } from "../../domain/planning/planner";
import { availableMinutes, type StudyPreferences } from "../../domain/planning/study-preferences";
import { parseDeadline } from "../../domain/planning/task-calendar";
import { analyzeWorkload, type WorkloadLevel } from "../../domain/planning/workload";
import type { Task } from "../../domain/task";
import { formatDeadline } from "../../domain/task-display";
import { useLocalDate } from "../../hooks/useLocalDate";

const levelLabels: Record<WorkloadLevel, string> = { low: "Низкая", medium: "Средняя", high: "Высокая" };
const issueLabels: Record<PlanIssue["reason"], string> = {
  invalid_deadline: "Некорректный дедлайн",
  overdue: "Дедлайн прошёл",
  insufficient_time: "Не хватает доступного времени",
  horizon_exceeded: "За пределами горизонта планирования",
};

export function PlanningPreview({ tasks, preferences }: { tasks: readonly Task[]; preferences: StudyPreferences }) {
  const today = useLocalDate();
  const calculation = useMemo(() => (
    parseDeadline(today) ? {
      workload: analyzeWorkload(tasks, today, preferences),
      plan: createCalendarPlan(tasks, today, preferences),
    } : null
  ), [tasks, today, preferences]);

  if (!calculation) {
    return <p role="status">Текущая дата выходит за поддерживаемый календарный диапазон.</p>;
  }

  const { workload, plan } = calculation;
  const limited = plan.issues.some((issue) => issue.reason === "horizon_exceeded");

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
      {plan.issues.length > 0 && (
        <section className="task-panel study-panel" aria-labelledby="study-issues">
          <h2 id="study-issues">Нераспределённое время</h2>
          {limited && (
            <p role="status">
              Горизонт автоматического расчёта заканчивается <time dateTime={plan.horizonEnd}>{formatDeadline(plan.horizonEnd)}</time>.
              {" "}Нераспределённые минуты остаются в оценке задачи.
            </p>
          )}
          <ul className="study-issues">
            {plan.issues.map((issue) => (
              <li key={issue.taskId}><strong>{issue.title}</strong> · {issueLabels[issue.reason]} · {issue.unallocatedMinutes} мин</li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}
