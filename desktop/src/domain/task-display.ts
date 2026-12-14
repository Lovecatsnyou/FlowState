import { parseDeadline } from "./planning/task-calendar";
import { isTaskError, type TaskPriority, type TaskStatus, type TaskValidationField } from "./task";

export const statusLabels: Record<TaskStatus, string> = {
  pending: "Новая",
  in_progress: "В процессе",
  completed: "Выполнена",
};

export const taskStatuses: readonly TaskStatus[] = ["pending", "in_progress", "completed"];
export const taskPriorities: readonly TaskPriority[] = ["Низкий", "Средний", "Высокий"];

export function formatDeadline(date: string): string {
  const [year, month, day] = date.split("-");
  return [day, month, year].join("-");
}

export function parseDisplayedDate(value: string): string | null {
  const match = /^(\d{2})[-./](\d{2})[-./](\d{4})$/.exec(value.trim());
  if (!match) return null;
  const [, day, month, year] = match;
  const key = `${year}-${month}-${day}`;
  return parseDeadline(key) ? key : null;
}

const validationMessages: Record<TaskValidationField, string> = {
  input: "Проверьте значения полей задачи.",
  id: "Некорректный идентификатор задачи.",
  title: "Укажите название задачи.",
  subject: "Укажите предмет.",
  deadline: "Укажите корректную календарную дату.",
  estimatedMinutes: "Введите целое число минут от 1 до 2 147 483 647.",
};

export function describeTaskError(error: unknown): string {
  if (!isTaskError(error)) return "Не удалось связаться с FlowState. Повторите попытку.";

  switch (error.code) {
    case "validation_error": return validationMessages[error.field];
    case "task_not_found": return "Задача больше не доступна. Обновите список.";
    case "database_unavailable": return "Локальная база SQLite недоступна.";
    case "profile_unavailable": return "Не удалось определить локальный профиль.";
    case "profile_changed": return "Локальный профиль изменился. Вернитесь к списку и повторите действие.";
    case "storage_error": return "Не удалось выполнить операцию с SQLite. Повторите попытку.";
  }
}
