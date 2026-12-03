import { Icon } from "../components/Icon";
import { TaskList } from "../components/tasks/TaskList";
import { TaskSummary } from "../components/tasks/TaskSummary";
import type { TasksController } from "../hooks/useTasks";

export function TasksPage({ controller }: { controller: TasksController }) {
  const { tasks, loading, error, reload } = controller;

  return (
    <section className="page tasks-page" aria-labelledby="tasks-title">
      <header className="page-header">
        <h1 id="tasks-title">Задачи</h1>
        <button type="button" className="icon-button" disabled={loading}
          aria-label="Обновить список" title="Обновить список" onClick={() => void reload()}>
          <Icon name="refresh" />
        </button>
      </header>

      <TaskSummary tasks={tasks} />
      {error ? (
        <div className="task-panel task-message" role="alert">
          <h2>Не удалось загрузить задачи</h2>
          <p>{error}</p>
          <button type="button" className="button button--secondary" onClick={() => void reload()}>
            Повторить загрузку
          </button>
        </div>
      ) : tasks === null ? (
        <div className="task-panel task-message" role="status">Загрузка задач…</div>
      ) : tasks.length === 0 ? (
        <div className="task-panel task-message">
          <span className="task-message__icon"><Icon name="tasks" /></span>
          <h2>Пока нет задач</h2>
        </div>
      ) : <TaskList tasks={tasks} />}
      {loading && tasks !== null && <span className="sr-only" role="status">Обновление списка…</span>}
    </section>
  );
}
