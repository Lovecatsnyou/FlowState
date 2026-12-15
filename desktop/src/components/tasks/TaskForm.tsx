import { useId, useRef, useState, type FormEvent } from "react";
import { estimatedTimeAfterTitleChange } from "../../domain/planning/task-estimation";
import type { CreateTaskInput, Task, TaskId, UpdateTaskInput } from "../../domain/task";
import { statusLabels, taskPriorities, taskStatuses } from "../../domain/task-display";
import { initialTaskDraft, maxEstimatedMinutes, taskPatch, validateTaskDraft, type TaskDraft, type TaskFormErrors } from "../../domain/task-edit";
import type { TaskMutation } from "../../hooks/useTasks";
import { TaskDialog, type TaskDialogProps } from "./TaskDialog";

type TaskFormProps = Pick<TaskDialogProps, "trigger" | "fallbackFocus" | "onDismiss"> & {
  task?: Task;
  onCreate: (input: CreateTaskInput) => Promise<TaskMutation>;
  onUpdate: (id: TaskId, input: UpdateTaskInput) => Promise<TaskMutation>;
};

export function TaskForm({ task, onCreate, onUpdate, ...dialog }: TaskFormProps) {
  const [draft, setDraft] = useState(() => initialTaskDraft(task));
  const [errors, setErrors] = useState<TaskFormErrors>({});
  const [message, setMessage] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const submitting = useRef(false);
  const minutesEntered = useRef(false);
  const formId = useId();

  function setField<K extends keyof TaskDraft>(field: K, value: TaskDraft[K]) {
    setDraft((current) => ({ ...current, [field]: value }));
    if (errors[field]) setErrors((current) => ({ ...current, [field]: undefined }));
    if (message) setMessage(null);
  }

  function changeTitle(title: string) {
    setField("title", title);
    const estimated = estimatedTimeAfterTitleChange(title, draft.estimatedMinutes, minutesEntered.current, !!task);
    if (estimated !== draft.estimatedMinutes) setField("estimatedMinutes", estimated);
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting.current) return;

    const validated = validateTaskDraft(draft);
    if ("errors" in validated) {
      setErrors(validated.errors);
      const invalid = Object.keys(validated.errors)[0];
      if (invalid) document.getElementById(formId + "-" + invalid)?.focus();
      return;
    }

    const patch = task ? taskPatch(task, validated.value) : null;
    if (patch && Object.keys(patch).length === 0) {
      setMessage("Измените хотя бы одно поле.");
      return;
    }

    submitting.current = true;
    setSaving(true);
    setErrors({});
    setMessage(null);
    const result = task && patch
      ? await onUpdate(task.id, patch)
      : await onCreate(validated.value);
    submitting.current = false;
    setSaving(false);

    if (result.ok) dialog.onDismiss();
    else setMessage(result.message);
  }

  function fieldId(field: keyof TaskDraft) { return formId + "-" + field; }
  function attributes(field: keyof TaskDraft) {
    return {
      id: fieldId(field),
      "aria-invalid": !!errors[field],
      "aria-describedby": errors[field] ? fieldId(field) + "-error" : undefined,
    };
  }
  function fieldError(field: keyof TaskDraft) {
    return errors[field] && <span className="field-error" id={fieldId(field) + "-error"} role="alert">{errors[field]}</span>;
  }

  return (
    <TaskDialog {...dialog} title={task ? "Редактирование задачи" : "Новая задача"} busy={saving}>
      <form className="task-form" noValidate onSubmit={(event) => void submit(event)}>
        <fieldset className="task-form__fields" disabled={saving}>
          <div className="form-field form-field--wide">
            <label htmlFor={fieldId("title")}>Название</label>
            <input {...attributes("title")} data-initial-focus required value={draft.title}
              onChange={(event) => changeTitle(event.target.value)} />
            {fieldError("title")}
          </div>
          <div className="form-field form-field--wide">
            <label htmlFor={fieldId("subject")}>Предмет</label>
            <input {...attributes("subject")} required value={draft.subject}
              onChange={(event) => setField("subject", event.target.value)} />
            {fieldError("subject")}
          </div>
          <div className="form-field">
            <label htmlFor={fieldId("deadline")}>Дедлайн</label>
            <input {...attributes("deadline")} required placeholder="ДД-ММ-ГГГГ" value={draft.deadline}
              onChange={(event) => setField("deadline", event.target.value)} />
            {fieldError("deadline")}
          </div>
          <div className="form-field">
            <label htmlFor={fieldId("estimatedMinutes")}>Время (мин)</label>
            <input {...attributes("estimatedMinutes")} required type="number" min={1} max={maxEstimatedMinutes} step={1}
              value={draft.estimatedMinutes} onChange={(event) => {
                minutesEntered.current = true;
                setField("estimatedMinutes", event.target.value);
              }} />
            {fieldError("estimatedMinutes")}
          </div>
          <div className="form-field">
            <label htmlFor={fieldId("priority")}>Приоритет</label>
            <select id={fieldId("priority")} value={draft.priority} onChange={(event) => {
              const priority = taskPriorities.find((value) => value === event.target.value);
              if (priority) setField("priority", priority);
            }}>
              {taskPriorities.map((value) => <option key={value} value={value}>{value}</option>)}
            </select>
          </div>
          <div className="form-field">
            <label htmlFor={fieldId("status")}>Статус</label>
            <select id={fieldId("status")} value={draft.status} onChange={(event) => {
              const status = taskStatuses.find((value) => value === event.target.value);
              if (status) setField("status", status);
            }}>
              {taskStatuses.map((value) => <option key={value} value={value}>{statusLabels[value]}</option>)}
            </select>
          </div>
        </fieldset>
        {message && <p className="inline-error" role="alert">{message}</p>}
        <div className="task-dialog__actions">
          <button type="button" className="button" disabled={saving} onClick={dialog.onDismiss}>Отмена</button>
          <button type="submit" className="button button--primary" disabled={saving}>
            {saving ? "Сохранение…" : task ? "Сохранить изменения" : "Создать задачу"}
          </button>
        </div>
      </form>
    </TaskDialog>
  );
}
