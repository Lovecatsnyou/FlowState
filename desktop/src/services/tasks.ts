import { invokeForProfile } from "./profile";
import type { CreateTaskInput, Task, TaskId, UpdateTaskInput } from "../domain/task";

export function createTask(input: CreateTaskInput, profileRevision = 0): Promise<Task> {
  return invokeForProfile<Task>("create_task", profileRevision, { input });
}

export function listTasks(profileRevision = 0): Promise<Task[]> {
  return invokeForProfile<Task[]>("list_tasks", profileRevision);
}

export function getTask(id: TaskId, profileRevision = 0): Promise<Task> {
  return invokeForProfile<Task>("get_task", profileRevision, { id });
}

export function updateTask(id: TaskId, input: UpdateTaskInput, profileRevision = 0): Promise<Task> {
  return invokeForProfile<Task>("update_task", profileRevision, { id, input });
}

export function deleteTask(id: TaskId, profileRevision = 0): Promise<TaskId> {
  return invokeForProfile<TaskId>("delete_task", profileRevision, { id });
}
