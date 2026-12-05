import type { Task, UpdateTaskInput } from "../../domain/task";
import { formatDeadline, statusLabels, taskPriorities, taskStatuses } from "../../domain/task-display";
import { Icon } from "../Icon";

interface TaskListProps {
  tasks: readonly Task[];
  disabled: boolean;
  onEdit: (task: Task, trigger: HTMLButtonElement) => void;
  onDelete: (task: Task, trigger: HTMLButtonElement) => void;
  onChange: (task: Task, input: UpdateTaskInput) => void;
}

export function TaskList({ tasks, disabled, onEdit, onDelete, onChange }: TaskListProps) {
  return (
    <div className="task-panel">
      <div className="task-columns task-columns--header" aria-hidden="true">
        <span>Задача</span><span>Дедлайн и время</span><span>Приоритет</span><span>Статус</span><span>Действия</span>
      </div>
      <ul className="task-list" aria-label="Список задач">
        {tasks.map((task) => (
          <li className="task-columns task-row" key={task.id}>
            <div className="task-row__heading">
              <h2>{task.title}</h2>
              <p>{task.subject}</p>
            </div>
            <div className="task-row__schedule">
              <time aria-label={`Дедлайн: ${formatDeadline(task.deadline)}`} dateTime={task.deadline}>{formatDeadline(task.deadline)}</time>
              <span>{task.estimatedMinutes} мин</span>
            </div>
            <div className="chip-control">
              <select className="task-chip" data-priority={task.priority} value={task.priority} disabled={disabled}
                aria-label={`Приоритет: ${task.title}`} onChange={(event) => {
                  const priority = taskPriorities.find((value) => value === event.target.value);
                  if (priority && priority !== task.priority) onChange(task, { priority });
                }}>
                {taskPriorities.map((value) => <option key={value} value={value}>{value}</option>)}
              </select>
              <Icon name="chevron" />
            </div>
            <div className="chip-control">
              <select className="task-chip" data-status={task.status} value={task.status} disabled={disabled}
                aria-label={`Статус: ${task.title}`} onChange={(event) => {
                  const status = taskStatuses.find((value) => value === event.target.value);
                  if (status && status !== task.status) onChange(task, { status });
                }}>
                {taskStatuses.map((value) => <option key={value} value={value}>{statusLabels[value]}</option>)}
              </select>
              <Icon name="chevron" />
            </div>
            <div className="task-row__actions">
              <button type="button" className="icon-button icon-button--quiet" disabled={disabled}
                aria-label={`Редактировать: ${task.title}`} title="Редактировать"
                onClick={(event) => onEdit(task, event.currentTarget)}>
                <Icon name="edit" />
              </button>
              <button type="button" className="icon-button icon-button--quiet icon-button--danger" disabled={disabled}
                aria-label={`Удалить: ${task.title}`} title="Удалить"
                onClick={(event) => onDelete(task, event.currentTarget)}>
                <Icon name="delete" />
              </button>
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}
