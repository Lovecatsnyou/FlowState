export type DatabaseErrorCode =
  | "storage_unavailable"
  | "unknown_database"
  | "incompatible_schema"
  | "migration_failed";

export type DatabaseStatus = { storage: "sqlite" } & (
  | { state: "ready"; schemaVersion: number }
  | { state: "error"; schemaVersion: number | null; error: DatabaseErrorCode }
);
