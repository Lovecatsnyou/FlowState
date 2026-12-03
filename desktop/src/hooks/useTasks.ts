import { useCallback, useEffect, useRef, useState } from "react";
import type { Task } from "../domain/task";
import { describeTaskError } from "../domain/task-display";
import { listTasks } from "../services/tasks";

interface TaskSnapshot {
  tasks: Task[] | null;
  loading: boolean;
  error: string | null;
}

export function useTasks() {
  const [snapshot, setSnapshot] = useState<TaskSnapshot>({
    tasks: null, loading: true, error: null,
  });
  const generation = useRef(0);

  const reload = useCallback(async () => {
    const request = ++generation.current;
    setSnapshot((previous) => ({ ...previous, loading: true, error: null }));

    try {
      const tasks = await listTasks();
      if (request === generation.current) setSnapshot({ tasks, loading: false, error: null });
    } catch (error) {
      if (request === generation.current) {
        setSnapshot({ tasks: null, loading: false, error: describeTaskError(error) });
      }
    }
  }, []);

  useEffect(() => {
    void reload();
    return () => { generation.current += 1; };
  }, [reload]);

  return { ...snapshot, reload };
}

export type TasksController = ReturnType<typeof useTasks>;
