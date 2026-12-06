import { useCallback, useEffect, useRef, useState } from "react";
import { isTaskError, type CreateTaskInput, type Task, type TaskId, type UpdateTaskInput } from "../domain/task";
import { describeTaskError } from "../domain/task-display";
import { createTask, deleteTask, listTasks, updateTask } from "../services/tasks";

interface TaskSnapshot {
  tasks: Task[] | null;
  loading: boolean;
  error: string | null;
}

export type TaskMutation = { ok: true } | { ok: false; message: string };

function mergeSavedTask(tasks: Task[], task: Task): Task[] {
  return tasks.some((existing) => existing.id === task.id)
    ? tasks.map((existing) => existing.id === task.id ? task : existing)
    : [...tasks, task];
}

export function useTasks(profileRevision: number, onProfileChange: (revision: number) => void) {
  const [snapshot, setSnapshot] = useState<TaskSnapshot>({
    tasks: null, loading: true, error: null,
  });
  const [saving, setSaving] = useState(false);
  const generation = useRef(0);
  const writeInFlight = useRef(false);

  const reload = useCallback(async () => {
    if (writeInFlight.current) return;
    const request = ++generation.current;
    setSnapshot((previous) => ({ ...previous, loading: true, error: null }));

    try {
      const tasks = await listTasks(profileRevision);
      if (request === generation.current) setSnapshot({ tasks, loading: false, error: null });
    } catch (error) {
      if (request === generation.current) {
        if (isTaskError(error) && error.code === "profile_changed") onProfileChange(profileRevision);
        setSnapshot((previous) => ({ ...previous, loading: false, error: describeTaskError(error) }));
      }
    }
  }, [profileRevision, onProfileChange]);

  useEffect(() => {
    void reload();
    return () => { generation.current += 1; };
  }, [reload]);

  async function write<T>(operation: () => Promise<T>, apply: (tasks: Task[], result: T) => Task[]): Promise<TaskMutation> {
    if (writeInFlight.current) return { ok: false, message: "Подождите завершения текущей операции." };

    writeInFlight.current = true;
    const request = ++generation.current;
    setSaving(true);
    setSnapshot((previous) => ({ ...previous, loading: false }));

    try {
      const saved = await operation();
      if (request === generation.current) {
        setSnapshot((previous) => ({
          ...previous,
          tasks: previous.tasks === null ? null : apply(previous.tasks, saved),
          loading: false,
        }));
      }
      return { ok: true };
    } catch (error) {
      if (request === generation.current && isTaskError(error) && error.code === "profile_changed") {
        onProfileChange(profileRevision);
      }
      return { ok: false, message: describeTaskError(error) };
    } finally {
      writeInFlight.current = false;
      if (request === generation.current) setSaving(false);
    }
  }

  return {
    ...snapshot,
    saving,
    reload,
    add: (input: CreateTaskInput) => write(() => createTask(input, profileRevision), mergeSavedTask),
    change: (id: TaskId, input: UpdateTaskInput) => write(() => updateTask(id, input, profileRevision), mergeSavedTask),
    remove: (id: TaskId) => write(() => deleteTask(id, profileRevision), (tasks, deletedId) => tasks.filter((task) => task.id !== deletedId)),
  };
}

export type TasksController = ReturnType<typeof useTasks>;
