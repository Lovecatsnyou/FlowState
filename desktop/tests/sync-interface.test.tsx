import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppShell } from "../src/components/layout/AppShell";
import type { Task } from "../src/domain/task";
import type { AuthStatus } from "../src/services/auth";
import type { SyncConflict, SyncStatus } from "../src/services/sync";

const ipc = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: ipc }));

const linked: AuthStatus = {
  phase: "authenticated", localProfile: "account", profileRevision: 4, email: "student@example.test",
  needsProfileChoice: false, storageWarning: false, remoteRevoked: null,
};
const guest: AuthStatus = { ...linked, phase: "guest", localProfile: "guest", profileRevision: 5, email: null };
const disabled: SyncStatus = {
  profileRevision: 4, enabled: false, pending: 1, conflicts: 0, lastSuccess: null,
  pullPending: true, phase: "disabled", error: null, dataRevision: 0,
};
const conflict: SyncConflict = {
  id: "c50a16ca-5f23-4f66-9c31-e9538dd40af0", kind: "task", reason: "changed",
  entityId: "11111111-1111-4111-8111-111111111111",
  local: { title: "Локальный отчёт", estimatedMinutes: 45 },
  cloudAvailable: true, cloud: { title: "Облачный отчёт", estimatedMinutes: 60 },
};
const imported: Task = {
  id: conflict.entityId, title: "Задача из облака", subject: "История", deadline: "9999-12-31",
  estimatedMinutes: 45, status: "pending", priority: "Средний", createdAt: 1, updatedAt: 1,
};
let auth: AuthStatus;
let status: SyncStatus;
let records: Task[];
let monday: number;
let getStatus: () => SyncStatus | Promise<SyncStatus>;

beforeEach(() => {
  auth = linked;
  status = disabled;
  records = [];
  monday = 180;
  getStatus = () => status;
  ipc.mockReset().mockImplementation(async (command: string) => {
    switch (command) {
      case "get_auth_status":
      case "refresh_auth_session": return auth;
      case "sign_out":
        auth = guest;
        records = [];
        status = { ...disabled, profileRevision: 5, phase: "local", pending: 0 };
        getStatus = () => status;
        return auth;
      case "get_database_status": return { storage: "sqlite", state: "ready", schemaVersion: 3 };
      case "list_tasks": return [...records];
      case "get_study_preferences":
        return { monday, tuesday: 180, wednesday: 180, thursday: 180, friday: 180, saturday: 180, sunday: 180 };
      case "get_sync_status": return getStatus();
      case "enable_sync": return status = { ...status, enabled: true, phase: "pending" };
      case "disable_sync": return status = { ...status, enabled: false, phase: "disabled" };
      case "synchronize_now": return status = { ...status, phase: "syncing" };
      case "list_sync_conflicts": return [conflict];
      case "resolve_sync_conflict": return status = { ...status, conflicts: 0, phase: "pending" };
      default: throw Error("Unexpected IPC command: " + command);
    }
  });
});

afterEach(cleanup);

async function account() {
  const user = userEvent.setup();
  render(<AppShell />);
  await user.click(screen.getByRole("button", { name: "Аккаунт" }));
  return user;
}

describe("FLOW-35 synchronization interface", () => {
  it("requires explicit consent before enabling and keeps pending writes when disabled", async () => {
    const user = await account();
    const enable = await screen.findByRole("button", { name: "Включить синхронизацию" }) as HTMLButtonElement;
    expect(enable.disabled).toBe(true);
    expect(ipc).not.toHaveBeenCalledWith("enable_sync", expect.anything());
    await user.click(screen.getByRole("checkbox", { name: /Отправлять учебные задачи/ }));
    await user.click(enable);
    await screen.findByText("Ожидание обмена");
    expect(ipc).toHaveBeenCalledWith("enable_sync", { profileRevision: 4 });
    await user.click(screen.getByRole("button", { name: "Отключить синхронизацию" }));
    await screen.findByText("Синхронизация отключена");
    expect(screen.getByText("В очереди").parentElement?.textContent).toBe("В очереди1");
  });

  it("keeps a signed-in profile and its queue when the server denies sync access", async () => {
    status = { ...disabled, enabled: true, phase: "access_denied", error: "access_denied" };
    const user = await account();

    await screen.findByText("Нет доступа к облачной синхронизации");
    expect(screen.getByRole("alert").textContent).toContain("Локальные данные и очередь сохранены");
    expect(screen.queryByText("Требуется повторный вход")).toBeNull();
    expect(screen.getByText("В очереди").parentElement?.textContent).toBe("В очереди1");
    expect(screen.getByRole("button", { name: "Выйти" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Синхронизировать" }));
    expect(ipc).toHaveBeenCalledWith("synchronize_now", { profileRevision: 4 });
  });

  it("shows both conflict versions and sends only the selected conflict ID and decision", async () => {
    status = { ...disabled, enabled: true, pending: 0, conflicts: 1, phase: "conflict", pullPending: false };
    const user = await account();
    await user.click(await screen.findByText("Локальный отчёт", { selector: "summary" }));
    expect(screen.getByText("Облачный отчёт")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Принять облачную версию" }));
    expect(ipc).toHaveBeenCalledWith("resolve_sync_conflict", {
      profileRevision: 4, conflictId: conflict.id, decision: "cloud",
    });
    await waitFor(() => expect(screen.queryByText("Облачный отчёт")).toBeNull());
  });

  it("refreshes the shared task and preference snapshots after an inbound SQLite revision", async () => {
    status = { ...disabled, enabled: true, phase: "pending" };
    const user = userEvent.setup();
    render(<AppShell />);
    expect((await screen.findByText("Всего задач")).parentElement?.textContent).toBe("Всего задач0");
    records = [imported];
    monday = 27;
    status = { ...status, phase: "synced", pullPending: false, pending: 0, dataRevision: 1 };
    fireEvent.focus(window);
    await waitFor(() => expect(screen.getByText("Всего задач").parentElement?.textContent).toBe("Всего задач1"));
    await user.click(screen.getByRole("button", { name: "Задачи" }));
    expect(await screen.findByText("Задача из облака")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Настройки" }));
    expect((await screen.findByRole("spinbutton", { name: "Понедельник" }) as HTMLInputElement).value).toBe("27");
  });

  it("discards a delayed status from the old profile even while that read is pending", async () => {
    status = { ...disabled, enabled: true, pending: 0, phase: "synced", pullPending: false };
    const user = await account();
    const panel = await screen.findByRole("region", { name: "Облачная синхронизация" });
    await within(panel).findByText("Синхронизировано");
    let complete!: (value: SyncStatus) => void;
    getStatus = () => new Promise<SyncStatus>((resolve) => { complete = resolve; });
    fireEvent.focus(window);
    await waitFor(() => expect(complete).toBeTypeOf("function"));
    await user.click(screen.getByRole("button", { name: "Выйти" }));
    await within(await screen.findByRole("region", { name: "Облачная синхронизация" })).findByText("Локальный режим");
    await act(() => complete({ ...disabled, enabled: true, phase: "synced", pending: 80 }));
    expect(screen.queryByText("Синхронизировано")).toBeNull();
    expect(screen.queryByText("80")).toBeNull();
  });
});
