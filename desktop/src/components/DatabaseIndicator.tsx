import type { DatabaseErrorCode, DatabaseStatus } from "../domain/database-status";

export type DatabaseConnection = DatabaseStatus | "loading" | "ipc_error";

const databaseErrors: Record<DatabaseErrorCode, string> = {
  storage_unavailable: "Не удалось открыть локальную базу SQLite",
  unknown_database: "Файл SQLite не распознан как база FlowState",
  incompatible_schema: "Версия схемы SQLite несовместима с этой версией FlowState",
  migration_failed: "Не удалось подготовить схему SQLite",
};

const compactStatus = { loading: "Проверка…", connected: "Готова", failed: "Ошибка" };

export function DatabaseIndicator({ connection }: { connection: DatabaseConnection }) {
  let label: string;
  let status: "loading" | "connected" | "failed";

  if (connection === "loading") {
    label = "Проверка SQLite…";
    status = "loading";
  } else if (connection === "ipc_error") {
    label = "Не удалось получить состояние SQLite";
    status = "failed";
  } else if (connection.state === "ready") {
    label = "SQLite готова";
    status = "connected";
  } else {
    label = databaseErrors[connection.error];
    status = "failed";
  }

  return (
    <p className="connection__status database-status" data-status={status} role="status" title={label}>
      <span className="connection__dot" aria-hidden="true" />
      <span className="database-status__label">{label}</span>
      <span className="database-status__compact" aria-hidden="true">SQLite<br />{compactStatus[status]}</span>
    </p>
  );
}
