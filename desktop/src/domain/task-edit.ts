import type { Task, TaskFields, UpdateTaskInput } from "./task";

export const maxEstimatedMinutes = 2_147_483_647;

export interface TaskDraft extends Omit<TaskFields, "estimatedMinutes"> {
  estimatedMinutes: string;
}

export type TaskFormErrors = Partial<Record<keyof TaskDraft, string>>;

export function initialTaskDraft(task?: Task): TaskDraft {
  return {
    title: task?.title ?? "",
    subject: task?.subject ?? "",
    deadline: task?.deadline ?? "",
    estimatedMinutes: task ? String(task.estimatedMinutes) : "",
    priority: task?.priority ?? "Средний",
    status: task?.status ?? "pending",
  };
}

function isCalendarDate(value: string) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const [year, month, day] = value.split("-").map(Number);
  const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
  const daysPerMonth = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
  return day >= 1 && day <= daysPerMonth[month - 1];
}

export function validateTaskDraft(draft: TaskDraft):
  { value: TaskFields } | { errors: TaskFormErrors } {
  const title = draft.title.trim();
  const subject = draft.subject.trim();
  const estimatedMinutes = Number(draft.estimatedMinutes);
  const errors: TaskFormErrors = {};

  if (!title) errors.title = "Укажите название задачи.";
  if (!subject) errors.subject = "Укажите предмет.";
  if (!isCalendarDate(draft.deadline)) errors.deadline = "Укажите корректную календарную дату.";
  if (!Number.isInteger(estimatedMinutes) || estimatedMinutes < 1 || estimatedMinutes > maxEstimatedMinutes) {
    errors.estimatedMinutes = "Введите целое число минут от 1 до 2 147 483 647.";
  }

  if (Object.keys(errors).length > 0) return { errors };
  return { value: { ...draft, title, subject, estimatedMinutes } };
}

const editableFields = ["title", "subject", "deadline", "estimatedMinutes", "priority", "status"] as const;

export function taskPatch(task: Task, value: TaskFields): UpdateTaskInput {
  const patch: UpdateTaskInput = { ...value };
  for (const field of editableFields) {
    if (task[field] === value[field]) delete patch[field];
  }
  return patch;
}
