import type { Section } from "../components/layout/Sidebar";
import { WorkloadOverview } from "../components/dashboard/WorkloadOverview";
import { PlanIssues, PlanSessions, PlanTotals } from "../components/planning/PlanDetails";
import { formatDeadline } from "../domain/task-display";
import type { PlanningView } from "../domain/planning/view";

const metrics = [
  ["total", "Всего задач"], ["pending", "Ожидают"], ["in_progress", "В процессе"],
  ["completed", "Выполнено"], ["overdue", "Просрочено"],
] as const;

export function DashboardPage({ view, navigate }: { view: PlanningView; navigate: (section: Section) => void }) {
  const { today, counts, workload, plan, preferences, upcoming } = view;
  const todayPlan = plan.day(today);
  return (
    <>
      <div className="study-controls dashboard-links" role="group" aria-label="Быстрые переходы">
        <button type="button" className="button button--primary" onClick={() => navigate("tasks")}>К задачам</button>
        <button type="button" className="button" onClick={() => navigate("calendar")}>Открыть календарь</button>
        <button type="button" className="button" onClick={() => navigate("planner")}>Посмотреть план</button>
        <button type="button" className="button" onClick={() => navigate("settings")}>Настроить доступность</button>
      </div>
      <dl className="dashboard-metrics" aria-label="Показатели задач">
        {metrics.map(([key, label]) => (
          <div key={key} className="task-panel dashboard-metric" data-metric={key}>
            <dt>{label}</dt><dd>{counts[key]}</dd>
          </div>
        ))}
      </dl>
      <div className="dashboard-grid">
        <WorkloadOverview days={workload} preferences={preferences} />
        <section className="task-panel study-panel">
          <h2>План на сегодня</h2>
          <time className="study-muted" dateTime={today}>{formatDeadline(today)}</time>
          {todayPlan && <>
            <PlanTotals day={todayPlan} />
            <PlanSessions items={todayPlan.tasks} />
          </>}
        </section>
        <section className="task-panel study-panel">
          <h2>Ближайшие дедлайны</h2>
          {upcoming.length === 0 ? <p>Ближайших дедлайнов нет.</p> : (
            <ul className="study-items" aria-label="Ближайшие дедлайны">
              {upcoming.map((task) => (
                <li key={task.id}>
                  <div><strong>{task.title}</strong><p className="study-muted">{task.subject}</p></div>
                  <time dateTime={task.deadline}>{formatDeadline(task.deadline)}</time>
                </li>
              ))}
            </ul>
          )}
        </section>
        <PlanIssues issues={plan.issues} horizonEnd={plan.horizonEnd} />
      </div>
    </>
  );
}
