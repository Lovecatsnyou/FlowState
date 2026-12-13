import { useState, type FormEvent } from "react";
import { CalendarSessions } from "../components/calendar/CalendarSessions";
import { PagedList } from "../components/planning/PlanDetails";
import { Icon } from "../components/Icon";
import { formatCalendarMonth, getCalendarDays, monthForDate, monthStart, parseDeadline, shiftMonth } from "../domain/planning/task-calendar";
import { formatDeadline, statusLabels } from "../domain/task-display";
import type { PlanningView } from "../domain/planning/view";

const weekdays = [
  ["Пн", "Понедельник"], ["Вт", "Вторник"], ["Ср", "Среда"], ["Чт", "Четверг"],
  ["Пт", "Пятница"], ["Сб", "Суббота"], ["Вс", "Воскресенье"],
] as const;

export function CalendarPage({ view }: { view: PlanningView }) {
  const [picked, setPicked] = useState<string | null>(null);
  const [jump, setJump] = useState("");
  const [jumpError, setJumpError] = useState(false);
  const { today, deadlines, plan } = view;
  const selected = picked ?? today;
  const month = monthForDate(selected);
  const previous = shiftMonth(month, -1);
  const next = shiftMonth(month, 1);
  const cells = getCalendarDays(month);
  const selectedTasks = deadlines.get(selected) ?? [];

  function parseUserDate(input: string): string | null {
    const match = input.trim().match(/^(\d{2})[-./](\d{2})[-./](\d{4})$/);
    if (!match) return null;
    const [, day, month, year] = match;
    const iso = `${year}-${month}-${day}`;
    return parseDeadline(iso) ? iso : null;
  }

  function jumpToDate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const isoDate = parseUserDate(jump);
    if (!isoDate) {
      setJumpError(true);
      return;
    }
    setPicked(isoDate);
    setJump("");
    setJumpError(false);
  }

  return (
    <div className="calendar-layout">
      <section className="task-panel study-panel calendar-month" aria-labelledby="calendar-month">
        <header className="calendar-toolbar">
          <h2 id="calendar-month" aria-live="polite">{formatCalendarMonth(month)}</h2>
          <div className="study-controls" aria-label="Навигация по месяцам" role="group">
            <button type="button" className="icon-button" disabled={!previous} aria-label="Предыдущий месяц"
              onClick={() => previous && setPicked(monthStart(previous))}><span aria-hidden="true">←</span></button>
            <button type="button" className="button" onClick={() => setPicked(null)}>Сегодня</button>
            <button type="button" className="icon-button" disabled={!next} aria-label="Следующий месяц"
              onClick={() => next && setPicked(monthStart(next))}><span aria-hidden="true">→</span></button>
          </div>
        </header>
        <table className="calendar-grid" aria-labelledby="calendar-month">
          <thead><tr>{weekdays.map(([short, full]) => <th key={short} scope="col" aria-label={full}>{short}</th>)}</tr></thead>
          <tbody>
            {Array.from({ length: cells.length / 7 }, (_, row) => (
              <tr key={row}>
                {cells.slice(row * 7, row * 7 + 7).map((cell, column) => {
                  if (!cell) return <td key={column} className="calendar-blank" />;
                  const count = deadlines.get(cell.key)?.length ?? 0;
                  const sessions = plan.day(cell.key)?.tasks.length ?? 0;
                  return (
                    <td key={column} data-outside={!cell.inMonth}>
                      <button type="button" className="calendar-day" aria-pressed={selected === cell.key}
                        aria-current={today === cell.key ? "date" : undefined}
                        aria-label={`${formatDeadline(cell.key)} · Дедлайнов ${count}${sessions ? ` · Учебных сессий ${sessions}` : ""}`}
                        onClick={() => setPicked(cell.key)}>
                        <time dateTime={cell.key}>{cell.number}</time>
                        {count > 0 && (
                          <span aria-hidden="true" className="calendar-marker">
                            <Icon name="tasks" />{count > 99 ? "99+" : count}
                          </span>
                        )}
                        {sessions > 0 && (
                          <span aria-hidden="true" className="calendar-marker calendar-marker--sessions">
                            <Icon name="clock" />{sessions > 99 ? "99+" : sessions}
                          </span>
                        )}
                      </button>
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
        <div className="calendar-legend">
          <span><Icon name="tasks" /> Дедлайны</span>
          <span className="calendar-marker--sessions"><Icon name="clock" /> Учебные сессии</span>
        </div>
        <form className="calendar-jump" noValidate onSubmit={jumpToDate}>
          <label className="form-field">
            Перейти к дате
            <input
              value={jump}
              placeholder="ДД-ММ-ГГГГ"
              aria-invalid={jumpError}
              aria-describedby={jumpError ? "calendar-jump-error" : undefined}
              onChange={(event) => {
                setJump(event.target.value);
                setJumpError(false);
              }}
            />
          </label>
          <button type="submit" className="button">Перейти</button>
          {jumpError && (
            <p id="calendar-jump-error" className="field-error" role="alert">
              Укажите дату в формате ДД-ММ-ГГГГ.
            </p>
          )}
        </form>
      </section>
      <section className="task-panel study-panel calendar-details" aria-labelledby="calendar-selection">
        <h2 id="calendar-selection">Выбранный день · {formatDeadline(selected)}</h2>
        <h3>Задачи с дедлайном</h3>
        {selectedTasks.length === 0 ? <p>Дедлайнов на этот день нет.</p> : (
          <PagedList key={selected} label="Задачи с дедлайном" items={selectedTasks} renderItem={(task) => (
            <li key={task.id}>
              <div><strong>{task.title}</strong><p className="study-muted">{task.subject}</p></div>
              <span className="study-muted">{statusLabels[task.status]} · {task.priority}</span>
            </li>
          )} />
        )}
        <CalendarSessions date={selected} plan={plan} />
      </section>
    </div>
  );
}
