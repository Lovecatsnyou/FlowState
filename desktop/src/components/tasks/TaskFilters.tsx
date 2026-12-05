import { statusLabels, taskPriorities, taskStatuses } from "../../domain/task-display";
import { sortLabels, type TaskFilters as Filters } from "../../domain/task-filters";
import { Icon } from "../Icon";

const sorting = ["deadline", "priority", "created"] as const;

export function TaskFilters({ value, onChange }: { value: Filters; onChange: (value: Filters) => void }) {
  return (
    <div className="task-filters" role="group" aria-label="Поиск и фильтры">
      <label className="form-field task-filters__search">
        Поиск
        <span className="search-field">
          <Icon name="search" />
          <input type="search" aria-label="Поиск задач" placeholder="Название или предмет" value={value.search}
            onChange={(event) => onChange({ ...value, search: event.target.value })} />
        </span>
      </label>
      <label className="form-field">
        Статус
        <select aria-label="Фильтр по статусу" value={value.status} onChange={(event) => {
          const status = taskStatuses.find((item) => item === event.target.value);
          onChange({ ...value, status: status ?? "all" });
        }}>
          <option value="all">Все статусы</option>
          {taskStatuses.map((status) => <option value={status} key={status}>{statusLabels[status]}</option>)}
        </select>
      </label>
      <label className="form-field">
        Приоритет
        <select aria-label="Фильтр по приоритету" value={value.priority} onChange={(event) => {
          const priority = taskPriorities.find((item) => item === event.target.value);
          onChange({ ...value, priority: priority ?? "all" });
        }}>
          <option value="all">Все приоритеты</option>
          {taskPriorities.map((priority) => <option value={priority} key={priority}>{priority}</option>)}
        </select>
      </label>
      <label className="form-field task-filters__sort">
        Сортировка
        <select value={value.sort} onChange={(event) => {
          const sort = sorting.find((item) => item === event.target.value);
          if (sort) onChange({ ...value, sort });
        }}>
          {sorting.map((sort) => <option value={sort} key={sort}>{sortLabels[sort]}</option>)}
        </select>
      </label>
    </div>
  );
}
