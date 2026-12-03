import { invoke } from "@tauri-apps/api/core";
import type { DatabaseStatus } from "../domain/database-status";

export function getDatabaseStatus(): Promise<DatabaseStatus> {
  return invoke<DatabaseStatus>("get_database_status");
}
