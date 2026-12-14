import { useState } from "react";
import { formatDeadline } from "../../domain/task-display";
import type { SyncController } from "../../hooks/useSync";
import { describeSyncError, type SyncConflict, type SyncPhase } from "../../services/sync";

const phases: Record<SyncPhase, string> = {
  local: "Локальный режим",
  disabled: "Синхронизация отключена",
  offline: "Нет соединения с сервером",
  pending: "Ожидание обмена",
  syncing: "Выполняется синхронизация…",
  synced: "Синхронизировано",
  reauthenticate: "Требуется повторный вход",
  access_denied: "Нет доступа к облачной синхронизации",
  conflict: "Есть конфликты",
  error: "Ошибка синхронизации",
};

const reasons: Record<SyncConflict["reason"], string> = {
  changed: "Локальная и облачная версии различаются.",
  deleted: "Задача удалена в облаке. Сохранение локальной версии создаст задачу с новым идентификатором.",
  incompatible: "Облачную запись нужно исправить в веб-версии. Локальные данные сохранены.",
  rejected: "Изменение не прошло проверку. Проверьте поля и длину текста.",
};

const fields: Record<string, string> = {
  title: "Задача", subject: "Предмет", deadline: "Дедлайн", estimatedMinutes: "Минуты",
  priority: "Приоритет", status: "Статус", monday: "Понедельник", tuesday: "Вторник",
  wednesday: "Среда", thursday: "Четверг", friday: "Пятница", saturday: "Суббота", sunday: "Воскресенье",
};
const values: Record<string, string> = { pending: "Ожидает", in_progress: "В процессе", completed: "Выполнена" };

function Snapshot({ value, unavailable = false }: { value: SyncConflict["local"]; unavailable?: boolean }) {
  if (unavailable) return <p>Версия недоступна.</p>;
  if (!value) return <p>Запись отсутствует.</p>;
  return <dl className="sync-fields">
    {Object.entries(fields).filter(([field]) => field in value).map(([field, label]) => {
      const item = value[field];
      const displayed = field === "deadline" && typeof item === "string" ? formatDeadline(item) : item;
      return <div key={field}><dt>{label}</dt><dd>{field === "status" ? (values[item] ?? item) : displayed}</dd></div>;
    })}
  </dl>;
}

export function SyncPanel({ sync, canEnable }: { sync: SyncController; canEnable: boolean }) {
  const [consent, setConsent] = useState(false);
  const { status, busy, request } = sync;
  const phase = status?.phase;
  const last = status?.lastSuccess && new Date(status.lastSuccess);
  const notice = sync.error ?? (status?.error ? describeSyncError(status.error) : null);

  return <section className="task-panel sync-panel" aria-labelledby="sync-title">
    <h2 id="sync-title">Облачная синхронизация</h2>
    <p role="status">{phase ? phases[phase] : notice ? "Состояние недоступно" : "Загрузка состояния…"}</p>
    {status && <dl className="sync-fields">
      <div><dt>В очереди</dt><dd>{status.pending}</dd></div>
      <div><dt>Конфликты</dt><dd>{status.conflicts}</dd></div>
      <div><dt>Последний успешный обмен</dt><dd>{last ? <time dateTime={last.toISOString()}>{last.toLocaleString("ru-RU")}</time> : "Пока не было"}</dd></div>
    </dl>}
    {notice && <p className="inline-error" role="alert">{notice}</p>}
    {status?.enabled ? <div className="account-actions">
      <button type="button" className="button button--primary" disabled={busy || phase === "syncing"}
        onClick={() => void request("synchronize_now")}>Синхронизировать</button>
      <button type="button" className="button" disabled={busy} onClick={() => {
        setConsent(false);
        void request("disable_sync");
      }}>Отключить синхронизацию</button>
    </div> : phase === "disabled" && <>
      <label className="sync-consent">
        <input type="checkbox" checked={consent} disabled={!canEnable || busy}
          onChange={(event) => setConsent(event.target.checked)} />
        Отправлять учебные задачи и недельную доступность этого профиля в подключённый аккаунт и получать его облачные изменения.
      </label>
      <button type="button" className="button button--primary" disabled={!canEnable || !consent || busy}
        onClick={() => void request("enable_sync")}>Включить синхронизацию</button>
    </>}
    {phase === "local" && <p>После входа и выбора профиля обмен можно включить здесь.</p>}
    {sync.conflicts.map((conflict) => <details className="sync-conflict" key={conflict.id}>
      <summary>{conflict.kind === "preferences" ? "Недельная доступность"
        : conflict.local?.title ?? conflict.cloud?.title ?? "Учебная задача"}</summary>
      <p>{reasons[conflict.reason]}</p>
      <div className="sync-versions">
        <section><h3>На устройстве</h3><Snapshot value={conflict.local} /></section>
        <section><h3>В облаке</h3><Snapshot value={conflict.cloud} unavailable={!conflict.cloudAvailable} /></section>
      </div>
      <div className="account-actions">
        <button type="button" className="button" disabled={busy || (conflict.reason === "incompatible" && !conflict.cloudAvailable)}
          onClick={() => void request("resolve_sync_conflict", { conflictId: conflict.id, decision: "local" })}>Сохранить локальную версию</button>
        <button type="button" className="button" disabled={busy || !conflict.cloudAvailable}
          onClick={() => void request("resolve_sync_conflict", { conflictId: conflict.id, decision: "cloud" })}>Принять облачную версию</button>
      </div>
    </details>)}
  </section>;
}
