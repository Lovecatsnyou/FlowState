import { useRef, useState } from "react";
import type { Task } from "../../domain/task";
import type { TaskMutation } from "../../hooks/useTasks";
import { TaskDialog, type TaskDialogProps } from "./TaskDialog";

type DeleteProps = Pick<TaskDialogProps, "trigger" | "fallbackFocus" | "onDismiss"> & {
  task: Task;
  onDelete: () => Promise<TaskMutation>;
};

export function DeleteTaskDialog({ task, onDelete, ...dialog }: DeleteProps) {
  const [deleting, setDeleting] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const submitted = useRef(false);

  async function confirm() {
    if (submitted.current) return;
    submitted.current = true;
    setDeleting(true);
    setMessage(null);
    const result = await onDelete();
    submitted.current = false;
    setDeleting(false);
    if (result.ok) dialog.onDismiss();
    else setMessage(result.message);
  }

  return (
    <TaskDialog {...dialog} title="Удалить задачу?" busy={deleting}>
      <p className="task-dialog__description">
        Задача «<strong>{task.title}</strong>» будет удалена из локальной базы. Восстановление недоступно.
      </p>
      {message && <p className="inline-error" role="alert">{message}</p>}
      <div className="task-dialog__actions">
        <button type="button" className="button" data-initial-focus disabled={deleting}
          onClick={dialog.onDismiss}>Отмена</button>
        <button type="button" className="button button--danger" disabled={deleting}
          onClick={() => void confirm()}>{deleting ? "Удаление…" : "Удалить задачу"}</button>
      </div>
    </TaskDialog>
  );
}
