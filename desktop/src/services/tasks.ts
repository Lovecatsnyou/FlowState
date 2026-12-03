import { invoke } from "@tauri-apps/api/core";
import type { CreateTaskInput, Task, TaskId, UpdateTaskInput } from "../domain/task";

export function createTask(input: CreateTaskInput): Promise<Task> {
  return invoke<Task>("create_task", { input });
}

export function listTasks(): Promise<Task[]> {
  return invoke<Task[]>("list_tasks");
}

export function getTask(id: TaskId): Promise<Task> {
  return invoke<Task>("get_task", { id });
}

export function updateTask(id: TaskId, input: UpdateTaskInput): Promise<Task> {
  return invoke<Task>("update_task", { id, input });
}

export function deleteTask(id: TaskId): Promise<TaskId> {
  return invoke<TaskId>("delete_task", { id });
}
