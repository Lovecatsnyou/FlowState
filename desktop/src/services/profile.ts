import { invoke } from "@tauri-apps/api/core";

export function invokeForProfile<T>(
  command: string, profileRevision: number, args?: Record<string, unknown>,
): Promise<T> {
  if (profileRevision !== 0) return invoke<T>(command, { ...args, profileRevision });
  return args ? invoke<T>(command, args) : invoke<T>(command);
}
