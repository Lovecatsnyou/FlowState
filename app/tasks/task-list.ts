import type { Task, TaskPriority, TaskStatus } from '../../lib/tasks';

export type TaskFilters = {
  status: 'all' | TaskStatus;
  priority: 'all' | TaskPriority;
  sort: 'deadline' | 'priority' | 'newest';
};

const priorityRank: Record<TaskPriority, number> = {
  Низкий: 1,
  Средний: 2,
  Высокий: 3,
};

export function getTaskList(tasks: readonly Task[], filters: TaskFilters, dateFilter: string) {
  // Входной порядок уже соответствует created_at DESC. Стабильная сортировка сохраняет его при равенстве.
  const visibleTasks = tasks.filter((task) =>
    (filters.status === 'all' || task.status === filters.status) &&
    (filters.priority === 'all' || task.priority === filters.priority) &&
    (!dateFilter || task.deadline === dateFilter)
  );

  if (filters.sort === 'deadline') {
    visibleTasks.sort((a, b) => {
      if (!a.deadline) return b.deadline ? 1 : 0;
      if (!b.deadline) return -1;
      return a.deadline.localeCompare(b.deadline);
    });
  } else if (filters.sort === 'priority') {
    visibleTasks.sort((a, b) => priorityRank[b.priority] - priorityRank[a.priority]);
  }

  return {
    visibleTasks,
    activeTasks: visibleTasks.filter((task) => task.status !== 'completed'),
    completedTasks: visibleTasks.filter((task) => task.status === 'completed'),
  };
}
