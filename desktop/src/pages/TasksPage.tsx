import { useMemo, useRef, useState } from "react";
import { Icon } from "../components/Icon";
import { DeleteTaskDialog } from "../components/tasks/DeleteTaskDialog";
import { TaskFilters } from "../components/tasks/TaskFilters";
import { TaskForm } from "../components/tasks/TaskForm";
import { TaskList } from "../components/tasks/TaskList";
import { TaskSummary } from "../components/tasks/TaskSummary";
import { defaultTaskFilters, selectTasks, type TaskFilters as Filters } from "../domain/task-filters";
import type { CreateTaskInput, Task, UpdateTaskInput } from "../domain/task";
import type { TasksController } from "../hooks/useTasks";

const tasksPerPage = 40;

type TaskModal =
  | { kind: "create"; trigger: HTMLElement }
  | { kind: "edit" | "delete"; task: Task; trigger: HTMLElement };

export function TasksPage({ controller }: { controller: TasksController }) {
  const { tasks, loading, saving, error, reload, add, change, remove } = controller;
  const [filters, setFilters] = useState(defaultTaskFilters);
  const visibleTasks = useMemo(() => tasks ? selectTasks(tasks, filters) : [], [tasks, filters]);
  const [offset, setOffset] = useState(0);
  const lastOffset = Math.max(0, Math.ceil(visibleTasks.length / tasksPerPage) - 1) * tasksPerPage;
  const start = Math.min(offset, lastOffset);
  const page = visibleTasks.slice(start, start + tasksPerPage);
  const [modal, setModal] = useState<TaskModal | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const addButton = useRef<HTMLButtonElement>(null);

  function updateFilters(value: Filters) {
    setFilters(value);
    setOffset(0);
  }

  function openModal(next: TaskModal) {
    setActionError(null);
    setModal(next);
  }

  function refresh() {
    setActionError(null);
    void reload();
  }

  async function create(input: CreateTaskInput) {
    const result = await add(input);
    if (result.ok) updateFilters({ ...defaultTaskFilters, sort: filters.sort });
    return result;
  }

  async function saveInline(task: Task, input: UpdateTaskInput) {
    setActionError(null);
    const result = await change(task.id, input);
    if (!result.ok) setActionError(result.message);
  }

  return (
    <section className="page tasks-page" aria-labelledby="tasks-title">
      <header className="page-header">
        <h1 id="tasks-title">Задачи</h1>
        <div className="page-header__actions">
          <button type="button" className="icon-button" disabled={loading || saving}
            aria-label="Обновить список" title="Обновить список" onClick={refresh}>
            <Icon name="refresh" />
          </button>
          <button ref={addButton} type="button" className="button button--primary" disabled={tasks === null || !!error || saving}
            onClick={(event) => openModal({ kind: "create", trigger: event.currentTarget })}>
            <Icon name="plus" /> Новая задача
          </button>
        </div>
      </header>

      <TaskSummary tasks={error ? null : tasks} />
      {tasks && tasks.length > 0 && !error && <TaskFilters value={filters} onChange={updateFilters} />}
      {actionError && <p className="inline-error" role="alert">{actionError}</p>}
      {error ? (
        <div className="task-panel task-message" role="alert">
          <h2>Не удалось загрузить задачи</h2>
          <p>{error}</p>
          <button type="button" className="button" onClick={refresh}>Повторить загрузку</button>
        </div>
      ) : tasks === null ? (
        <div className="task-panel task-message" role="status">Загрузка задач…</div>
      ) : tasks.length === 0 ? (
        <div className="task-panel task-message">
          <span className="task-message__icon"><Icon name="tasks" /></span>
          <h2>Пока нет задач</h2>
          <p>Создайте задачу, чтобы сохранить предмет, дедлайн и время на выполнение.</p>
        </div>
      ) : visibleTasks.length === 0 ? (
        <div className="task-panel task-message" role="status">
          <span className="task-message__icon"><Icon name="search" /></span>
          <h2>Задачи не найдены</h2>
          <button type="button" className="button"
            onClick={() => updateFilters({ ...defaultTaskFilters, sort: filters.sort })}>Сбросить фильтры</button>
        </div>
      ) : (
        <>
          {visibleTasks.length > tasksPerPage && (
            <nav className="study-controls" aria-label="Страницы списка задач">
              <button type="button" className="button" disabled={start === 0}
                onClick={() => setOffset(start - tasksPerPage)}>Предыдущая</button>
              <span aria-live="polite">
                {start + 1}–{Math.min(start + tasksPerPage, visibleTasks.length)} из {visibleTasks.length}
              </span>
              <button type="button" className="button" disabled={start === lastOffset}
                onClick={() => setOffset(start + tasksPerPage)}>Следующая</button>
            </nav>
          )}
          <TaskList tasks={page} disabled={saving}
            onEdit={(task, trigger) => openModal({ kind: "edit", task, trigger })}
            onDelete={(task, trigger) => openModal({ kind: "delete", task, trigger })}
            onChange={(task, input) => void saveInline(task, input)} />
        </>
      )}
      {loading && tasks !== null && <span className="sr-only" role="status">Обновление списка…</span>}
      {modal && (modal.kind === "delete" ? (
        <DeleteTaskDialog task={modal.task} trigger={modal.trigger} fallbackFocus={addButton}
          onDismiss={() => setModal(null)} onDelete={() => remove(modal.task.id)} />
      ) : (
        <TaskForm task={modal.kind === "edit" ? modal.task : undefined} trigger={modal.trigger}
          fallbackFocus={addButton} onDismiss={() => setModal(null)} onCreate={create} onUpdate={change} />
      ))}
    </section>
  );
}
