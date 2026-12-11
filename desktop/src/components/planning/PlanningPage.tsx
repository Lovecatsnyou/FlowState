import type { ReactNode } from "react";
import type { PlanningView } from "../../domain/planning/view";
import type { PlanningController } from "../../hooks/usePlanning";
import { Icon } from "../Icon";

export function PlanningPage({ title, data, children }: {
  title: string;
  data: PlanningController;
  children: (view: PlanningView) => ReactNode;
}) {
  const { error, validDate, view, loading, reload } = data;
  return (
    <section className="page study-page" aria-labelledby="planning-title">
      <header className="page-header">
        <h1 id="planning-title">{title}</h1>
        {view && (
          <button type="button" className="icon-button" onClick={reload} aria-label="Обновить данные" title="Обновить данные">
            <Icon name="refresh" />
          </button>
        )}
      </header>
      {loading ? <p role="status">Загрузка задач и доступности…</p>
        : error ? (
          <div className="task-panel task-message" role="alert">
            <h2>Не удалось загрузить данные</h2>
            <p>{error}</p>
            <button type="button" className="button" onClick={reload}>Повторить загрузку</button>
          </div>
        ) : !validDate ? <p role="status">Текущая дата выходит за поддерживаемый календарный диапазон.</p>
          : view && children(view)}
    </section>
  );
}
