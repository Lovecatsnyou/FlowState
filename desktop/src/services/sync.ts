import { invoke } from "@tauri-apps/api/core";

export type SyncPhase =
  | "local" | "disabled" | "offline" | "pending" | "syncing" | "synced"
  | "reauthenticate" | "access_denied" | "conflict" | "error";

export type SyncError =
  | "profile_changed" | "local_storage" | "configuration" | "authentication"
  | "access_denied" | "busy" | "network" | "timeout" | "rate_limited" | "server" | "incompatible"
  | "protocol" | "conflict_changed" | "invalid_decision";

export interface SyncStatus {
  profileRevision: number;
  enabled: boolean;
  dataRevision: number;
  pending: number;
  conflicts: number;
  lastSuccess: number | null;
  pullPending: boolean;
  phase: SyncPhase;
  error: SyncError | null;
}

type Snapshot = Record<string, string | number> | null;

export interface SyncConflict {
  id: string;
  reason: "changed" | "deleted" | "incompatible" | "rejected";
  kind: "task" | "preferences";
  entityId: string;
  local: Snapshot;
  cloudAvailable: boolean;
  cloud: Snapshot;
}

export type SyncCommand = "get_sync_status" | "enable_sync" | "disable_sync" | "synchronize_now" | "resolve_sync_conflict";
export type SyncDecision = "local" | "cloud";

export function syncStatus(command: SyncCommand, profileRevision: number, decision?: {
  conflictId: string;
  decision: SyncDecision;
}): Promise<SyncStatus> {
  return invoke(command, { profileRevision, ...decision });
}

export function syncConflicts(profileRevision: number): Promise<SyncConflict[]> {
  return invoke("list_sync_conflicts", { profileRevision });
}

const messages: Record<SyncError, string> = {
  profile_changed: "Активный профиль изменился.",
  local_storage: "Не удалось прочитать или сохранить состояние синхронизации.",
  configuration: "Проверьте конфигурацию проекта авторизации.",
  authentication: "Сессия не принята сервером. Войдите снова, чтобы продолжить синхронизацию.",
  access_denied: "Сервер запретил синхронизацию для этого аккаунта. Проверьте допуск аккаунта к пилоту и права RPC. Локальные данные и очередь сохранены.",
  busy: "Синхронизацию обслуживает другой экземпляр приложения.",
  network: "Облачный сервер недоступен. Изменения сохранены в SQLite.",
  timeout: "Облачный сервер не ответил вовремя. Изменения остались на устройстве.",
  rate_limited: "Сервер ограничил частоту запросов. Приложение повторит обмен после паузы.",
  server: "Сервер временно не может выполнить обмен.",
  incompatible: "Версия облачного протокола или облачный курсор несовместимы.",
  protocol: "Сервер вернул неподдерживаемый ответ. Очередь сохранена.",
  conflict_changed: "Конфликт уже изменился. Проверьте обновлённые версии.",
  invalid_decision: "Этот вариант разрешения сейчас недоступен.",
};

export function describeSyncError(error: unknown): string {
  return typeof error === "string" && Object.prototype.hasOwnProperty.call(messages, error)
    ? messages[error as SyncError] : "Не удалось получить состояние синхронизации.";
}
