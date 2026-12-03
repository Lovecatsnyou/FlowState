import type { Task } from "../../domain/task";
import { Icon, type IconName } from "../Icon";

export function TaskSummary({ tasks }: { tasks: readonly Task[] | null }) {
  const items: readonly { label: string; value: number | undefined; icon: IconName; style: string }[] = [
    { label: "Всего задач", value: tasks?.length, icon: "tasks", style: "total" },
    { label: "В процессе", value: tasks?.filter((task) => task.status === "in_progress").length, icon: "clock", style: "progress" },
    { label: "Выполнено", value: tasks?.filter((task) => task.status === "completed").length, icon: "check", style: "done" },
  ];

  return (
    <ul className="task-summary" aria-label="Сводка по задачам">
      {items.map(({ label, value, icon, style }) => (
        <li className="summary-card" key={label}>
          <div className="summary-card__icon" data-style={style}><Icon name={icon} /></div>
          <div>
            <span className="summary-card__label">{label}</span>
            <strong className="summary-card__value">{value ?? "—"}</strong>
          </div>
        </li>
      ))}
    </ul>
  );
}
