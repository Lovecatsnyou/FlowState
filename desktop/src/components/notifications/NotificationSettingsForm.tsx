import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  describeNotificationError, getNotificationSettings, getNotificationStatus, saveNotificationSettings, sendTestNotification,
  type NotificationSettings, type NotificationStatus,
} from "../../services/notifications";

const labels: Record<NotificationStatus, string> = {
  available: "Служба уведомлений доступна.",
  system_managed: "Разрешения и показ уведомлений управляются операционной системой.",
  denied: "Операционная система запретила уведомления. Проверьте её настройки.",
  unavailable: "Служба уведомлений недоступна. Проверьте системные настройки.",
};

const options = [
  ["deadlines", "Напоминать о дедлайнах"],
  ["overdue", "Напоминать о просроченных задачах"],
  ["dailyPlan", "Показывать учебный план на день"],
  ["workload", "Предупреждать о высокой нагрузке"],
  ["showTitles", "Показывать названия задач в системных уведомлениях"],
] as const;

export function NotificationSettingsForm({ revision, onProfileChange, onSaved }: {
  revision: number;
  onProfileChange: (revision: number) => void;
  onSaved: () => void;
}) {
  const [draft, setDraft] = useState<NotificationSettings | null>(null);
  const [status, setStatus] = useState<NotificationStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState("");
  const [reload, setReload] = useState(0);

  const handleError = useCallback((failure: unknown) => {
    if (failure === "profile_changed") onProfileChange(revision);
    setError(describeNotificationError(failure));
  }, [onProfileChange, revision]);

  useEffect(() => {
    let alive = true;
    void getNotificationSettings(revision).then(
      (settings) => { if (alive) setDraft(settings); },
      (failure) => { if (alive) handleError(failure); },
    );
    function probe() {
      void getNotificationStatus(revision).then(
        (result) => { if (alive) setStatus(result); },
        () => { if (alive) setStatus("unavailable"); },
      );
    }
    probe();
    window.addEventListener("focus", probe);
    return () => {
      alive = false;
      window.removeEventListener("focus", probe);
    };
  }, [handleError, revision, reload]);

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft || busy) return;
    setBusy(true);
    setError(null);
    setFeedback("");
    try {
      setDraft(await saveNotificationSettings(revision, draft));
      setFeedback("Настройки уведомлений сохранены.");
      onSaved();
    } catch (failure) {
      handleError(failure);
    } finally {
      setBusy(false);
    }
  }

  async function test() {
    if (busy) return;
    setBusy(true);
    setError(null);
    setFeedback("");
    try {
      await sendTestNotification(revision);
      setFeedback("Тестовое уведомление передано системе.");
    } catch (failure) {
      if (failure === "unavailable") setStatus("unavailable");
      handleError(failure);
    } finally {
      setBusy(false);
    }
  }

  return <section className="task-panel study-panel notification-panel" aria-labelledby="notification-heading">
    <h2 id="notification-heading">Уведомления</h2>
    <p>Напоминания работают, пока процесс FlowState запущен, включая свёрнутое окно.</p>
    <p role="status">{status ? labels[status] : "Проверка службы уведомлений…"}</p>
    {error && <p role="alert" className="inline-error">{error}</p>}
    {feedback && <p role="status">{feedback}</p>}
    {draft ? <form onSubmit={(event) => void save(event)}>
      <fieldset disabled={busy} className="notification-fields">
        <label><input type="checkbox" checked={draft.enabled}
          onChange={(event) => setDraft({ ...draft, enabled: event.target.checked })} />
          Включить уведомления</label>
        {options.map(([key, label]) => <label key={key}>
          <input type="checkbox" checked={draft[key]}
            onChange={(event) => setDraft({ ...draft, [key]: event.target.checked })} />{label}
        </label>)}
        <label className="form-field">Период предварительного напоминания
          <select value={draft.leadDays} onChange={(event) => setDraft({ ...draft,
            leadDays: Number(event.target.value) as NotificationSettings["leadDays"],
          })}>
            <option value={0}>В день дедлайна</option>
            <option value={1}>За один день</option>
            <option value={3}>За три дня</option>
            <option value={7}>За семь дней</option>
          </select>
        </label>
        <label className="form-field">Локальное время ежедневного уведомления
          <input type="time" required value={draft.dailyTime}
            onChange={(event) => setDraft({ ...draft, dailyTime: event.target.value })} />
        </label>
      </fieldset>
      <button className="button button--primary" disabled={busy} type="submit">Сохранить уведомления</button>
    </form> : error && <button className="button" type="button" onClick={() => {
      setError(null);
      setReload((value) => value + 1);
    }}>Повторить загрузку уведомлений</button>}
    <button className="button" type="button" disabled={busy || status === "denied"}
      onClick={() => void test()}>Отправить тестовое уведомление</button>
  </section>;
}
