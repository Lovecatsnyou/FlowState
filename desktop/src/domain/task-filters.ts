import type { Task, TaskPriority, TaskStatus } from "./task";

export const sortLabels = {
  deadline: "Сначала ближайшие",
  priority: "Сначала высокий приоритет",
  created: "Сначала новые",
} as const;

export interface TaskFilters {
  search: string;
  status: TaskStatus | "all";
  priority: TaskPriority | "all";
  sort: keyof typeof sortLabels;
}

export const defaultTaskFilters: TaskFilters = { search: "", status: "all", priority: "all", sort: "deadline" };

const priorityOrder: Record<TaskPriority, number> = { Высокий: 0, Средний: 1, Низкий: 2 };

function compareText(left: string, right: string) {
  return left < right ? -1 : left > right ? 1 : 0;
}

function searchText(value: string) {
  return value.normalize("NFC").trim().toLocaleLowerCase("ru");
}

export function selectTasks(tasks: readonly Task[], filters: TaskFilters): Task[] {
  const search = searchText(filters.search);

  return tasks.filter((task) =>
    (filters.status === "all" || task.status === filters.status)
    && (filters.priority === "all" || task.priority === filters.priority)
    && (!search || searchText(task.title).includes(search) || searchText(task.subject).includes(search)),
  ).sort((left, right) => {
    if (filters.sort === "priority") {
      const byPriority = priorityOrder[left.priority] - priorityOrder[right.priority];
      if (byPriority) return byPriority;
    }
    if (filters.sort === "created") {
      const byCreated = right.createdAt - left.createdAt;
      if (byCreated) return byCreated;
    }
    return compareText(left.deadline, right.deadline)
      || left.createdAt - right.createdAt
      || compareText(left.id, right.id);
  });
}
