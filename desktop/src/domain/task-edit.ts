import type { Task, TaskFields, UpdateTaskInput } from "./task";
import { formatDeadline, parseDisplayedDate } from "./task-display";

export const maxEstimatedMinutes = 2_147_483_647;

export interface TaskDraft extends Omit<TaskFields, "estimatedMinutes"> {
  estimatedMinutes: string;
}

export type TaskFormErrors = Partial<Record<keyof TaskDraft, string>>;

export function initialTaskDraft(task?: Task): TaskDraft {
  return {
    title: task?.title ?? "",
    subject: task?.subject ?? "",
    deadline: task ? formatDeadline(task.deadline) : "",
    estimatedMinutes: task ? String(task.estimatedMinutes) : "",
    priority: task?.priority ?? "Средний",
    status: task?.status ?? "pending",
  };
}

export function validateTaskDraft(draft: TaskDraft):
  { value: TaskFields } | { errors: TaskFormErrors } {
  const title = draft.title.trim();
  const subject = draft.subject.trim();
  const estimatedMinutes = Number(draft.estimatedMinutes);
  const deadline = parseDisplayedDate(draft.deadline);
  const errors: TaskFormErrors = {};

  if (!title) errors.title = "Укажите название задачи.";
  if (!subject) errors.subject = "Укажите предмет.";
  if (!deadline) errors.deadline = "Укажите корректную дату в формате ДД-ММ-ГГГГ.";
  if (!Number.isInteger(estimatedMinutes) || estimatedMinutes < 1 || estimatedMinutes > maxEstimatedMinutes) {
    errors.estimatedMinutes = "Введите целое число минут от 1 до 2 147 483 647.";
  }

  if (!deadline || Object.keys(errors).length > 0) return { errors };
  return { value: { ...draft, title, subject, deadline, estimatedMinutes } };
}

const editableFields = ["title", "subject", "deadline", "estimatedMinutes", "priority", "status"] as const;

export function taskPatch(task: Task, value: TaskFields): UpdateTaskInput {
  const patch: UpdateTaskInput = { ...value };
  for (const field of editableFields) {
    if (task[field] === value[field]) delete patch[field];
  }
  return patch;
}
