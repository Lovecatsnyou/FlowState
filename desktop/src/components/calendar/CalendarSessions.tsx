import { PlanSessions, PlanTotals } from "../planning/PlanDetails";
import type { PlanningView } from "../../domain/planning/view";
import { formatDeadline } from "../../domain/task-display";

export function CalendarSessions({ date, plan }: { date: string; plan: PlanningView["plan"] }) {
  const day = plan.day(date);
  return (
    <section className="calendar-sessions" aria-labelledby="calendar-sessions-heading">
      <h3 id="calendar-sessions-heading">Учебные сессии</h3>
      {day ? <>
        <PlanTotals day={day} />
        <PlanSessions key={date} items={day.tasks} />
      </> : date > plan.horizonEnd ? (
        <p className="study-muted">Учебный план после {formatDeadline(plan.horizonEnd)} не рассчитан.</p>
      ) : <p className="study-muted">Учебный план рассчитывается с сегодняшнего дня.</p>}
    </section>
  );
}
