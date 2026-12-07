import type { TaskPriority } from '../../lib/tasks';

export type TaskFormValues = {
  title: string;
  subject: string;
  deadline: string;
  estimatedTime: string;
  priority: TaskPriority;
};

type TaskFormValidationResult =
  | { ok: true; title: string; subject: string; estimatedMinutes: number }
  | { ok: false; error: string };

export function validateTaskForm(formValues: TaskFormValues): TaskFormValidationResult {
  const estimatedMinutes = Number(formValues.estimatedTime);
  const title = formValues.title.trim();
  const subject = formValues.subject.trim();

  if (!title || !subject) {
    return { ok: false, error: 'Заполните название задачи и предмет.' };
  }

  if (!formValues.deadline) {
    return { ok: false, error: 'Укажите дедлайн.' };
  }

  if (!Number.isFinite(estimatedMinutes) || estimatedMinutes <= 0) {
    return { ok: false, error: 'Укажите корректное время выполнения.' };
  }

  return { ok: true, title, subject, estimatedMinutes };
}
