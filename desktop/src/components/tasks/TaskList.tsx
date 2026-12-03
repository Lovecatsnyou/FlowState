import type { Task } from "../../domain/task";
import { formatDeadline, statusLabels } from "../../domain/task-display";

export function TaskList({ tasks }: { tasks: readonly Task[] }) {
  return (
    <div className="task-panel">
      <div className="task-columns task-columns--header" aria-hidden="true">
        <span>Задача</span><span>Дедлайн и время</span><span>Приоритет</span><span>Статус</span>
      </div>
      <ul className="task-list" aria-label="Список задач">
        {tasks.map((task) => (
          <li className="task-columns task-row" key={task.id}>
            <div className="task-row__heading">
              <h2>{task.title}</h2>
              <p>{task.subject}</p>
            </div>
            <div className="task-row__schedule">
              <time dateTime={task.deadline}>{formatDeadline(task.deadline)}</time>
              <span>{task.estimatedMinutes} мин</span>
            </div>
            <span className="task-chip" data-priority={task.priority}>{task.priority}</span>
            <span className="task-chip" data-status={task.status}>{statusLabels[task.status]}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}
