export type TaskId = string;
export type TaskStatus = "pending" | "in_progress" | "completed";
export type TaskPriority = "Низкий" | "Средний" | "Высокий";

export interface TaskFields {
  title: string;
  subject: string;
  /** Calendar date in YYYY-MM-DD. */
  deadline: string;
  estimatedMinutes: number;
  priority: TaskPriority;
  status: TaskStatus;
}

export interface Task extends TaskFields {
  id: TaskId;
  /** Unix time in milliseconds. */
  createdAt: number;
  updatedAt: number;
}

export type CreateTaskInput = Omit<TaskFields, "priority" | "status"> &
  Partial<Pick<TaskFields, "priority" | "status">>;
/** Send at least one field. Omitted fields keep their saved values. */
export type UpdateTaskInput = Partial<TaskFields>;

const validationFields = ["input", "id", "title", "subject", "deadline", "estimatedMinutes"] as const;
export type TaskValidationField = (typeof validationFields)[number];

export type TaskError =
  | { code: "validation_error"; field: TaskValidationField }
  | { code: "task_not_found" | "database_unavailable" | "profile_unavailable" | "profile_changed" | "storage_error" };

export function isTaskError(value: unknown): value is TaskError {
  if (typeof value !== "object" || value === null || !("code" in value)) return false;

  switch (value.code) {
    case "validation_error":
      return "field" in value && validationFields.some((field) => field === value.field);
    case "task_not_found":
    case "database_unavailable":
    case "profile_unavailable":
    case "profile_changed":
    case "storage_error":
      return true;
    default:
      return false;
  }
}
