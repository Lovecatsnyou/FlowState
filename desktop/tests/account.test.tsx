import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppShell } from "../src/components/layout/AppShell";
import type { AuthStatus } from "../src/services/auth";
import type { Task } from "../src/domain/task";

const ipc = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: ipc }));

const guest: AuthStatus = {
  phase: "guest", localProfile: "guest", profileRevision: 0, email: null,
  needsProfileChoice: false, storageWarning: false, remoteRevoked: null,
};
const verified: AuthStatus = {
  ...guest, phase: "authenticated", email: "student@example.test", needsProfileChoice: true,
};
const linked: AuthStatus = {
  ...verified, localProfile: "account", needsProfileChoice: false, profileRevision: 1,
};
const week = {
  monday: 180, tuesday: 180, wednesday: 180, thursday: 180,
  friday: 180, saturday: 180, sunday: 180,
};
const task = (title: string): Task => ({
  id: "11111111-1111-4111-8111-111111111111", title, subject: "Предмет", deadline: "2026-12-10",
  estimatedMinutes: 45, status: "pending", priority: "Средний", createdAt: 1, updatedAt: 1,
});

let status: AuthStatus;
const handlers: Record<string, (args?: { profileRevision?: number }) => unknown> = {};
beforeEach(() => {
  status = guest;
  for (const key of Object.keys(handlers)) delete handlers[key];
  ipc.mockReset().mockImplementation(async (command: string, args?: { profileRevision?: number }) => {
    if (handlers[command]) return handlers[command](args);
    switch (command) {
      case "get_auth_status": return status;
      case "get_database_status": return { storage: "sqlite", state: "ready", schemaVersion: 2 };
      case "list_tasks": return [task(args?.profileRevision === 1 ? "Локальная задача аккаунта" : "Гостевая задача")];
      case "get_study_preferences": return week;
      case "sign_in": return status = verified;
      case "link_guest_profile": return status = linked;
      case "sign_out": return status = { ...guest, remoteRevoked: false, profileRevision: 2 };
      default: throw Error("Unexpected IPC command: " + command);
    }
  });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

async function emailForm(user: ReturnType<typeof userEvent.setup>) {
  await user.type(await screen.findByLabelText("Email"), "student@example.test");
  await user.type(screen.getByLabelText("Пароль"), "example");
}

async function start() {
  const user = userEvent.setup();
  render(<AppShell />);
  await user.click(screen.getByRole("button", { name: "Аккаунт" }));
  return user;
}

describe("FLOW-34 account", () => {
  it("keeps local tasks available without configured cloud", async () => {
    status = { ...guest, phase: "configuration_missing" };
    const user = await start();
    expect(await screen.findByText("Облачная авторизация не настроена.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Войти" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Задачи" }));
    expect(await screen.findByText("Гостевая задача")).toBeTruthy();
  });

  it("shows a sign-in error and removes the submitted password from the form", async () => {
    handlers.sign_in = () => { throw { code: "invalid_credentials" }; };
    const user = await start();
    await emailForm(user);
    await user.click(screen.getByRole("button", { name: "Войти" }));
    expect(await screen.findByText("Неверный email или пароль.")).toBeTruthy();
    expect((screen.getByLabelText("Пароль") as HTMLInputElement).value).toBe("");
  });

  it("waits for email confirmation after registration", async () => {
    handlers.sign_up = () => status = { ...guest, phase: "email_confirmation" };
    const user = await start();
    await user.click(await screen.findByRole("button", { name: "Регистрация" }));
    await emailForm(user);
    await user.click(screen.getByRole("button", { name: "Создать аккаунт" }));
    expect(await screen.findByText("Подтвердите адрес по ссылке из письма, затем войдите.")).toBeTruthy();
    expect(ipc).toHaveBeenCalledWith("sign_up", { input: { email: "student@example.test", password: "example" } });
    expect(screen.queryByText("Связать текущие локальные данные с аккаунтом")).toBeNull();
  });

  it("requests a recovery code and returns to sign-in after updating the password", async () => {
    handlers.request_password_recovery = () => undefined;
    handlers.reset_password_with_code = () => undefined;
    const user = await start();
    await user.click(await screen.findByRole("button", { name: "Восстановить пароль" }));
    await user.type(screen.getByLabelText("Email аккаунта"), "student@example.test");
    await user.click(screen.getByRole("button", { name: "Отправить код" }));
    expect(ipc).toHaveBeenCalledWith("request_password_recovery", {
      input: { email: "student@example.test" },
    });
    await user.type(await screen.findByLabelText("Код из письма"), "012345");
    await user.type(screen.getByLabelText("Новый пароль"), "new fixture password");
    await user.click(screen.getByRole("button", { name: "Сменить пароль" }));
    await screen.findByText("Пароль изменён. Войдите с новым паролем.");
    expect(ipc).toHaveBeenCalledWith("reset_password_with_code", {
      input: { email: "student@example.test", code: "012345", password: "new fixture password" },
    });
    expect(screen.getByRole("button", { name: "Войти" })).toBeTruthy();
    expect(ipc.mock.calls.some(([command]) => command === "sign_in")).toBe(false);
  });

  it("isolates old task responses and requests both datasets with the new profile revision", async () => {
    let finishOld!: (result: Task[]) => void;
    handlers.list_tasks = (args) => args?.profileRevision
      ? [task(args.profileRevision === 1 ? "Локальная задача аккаунта" : "Новая гостевая задача")]
      : new Promise<Task[]>((resolve) => { finishOld = resolve; });
    const user = userEvent.setup();
    render(<AppShell />);
    await waitFor(() => expect(finishOld).toBeTypeOf("function"));
    await user.click(screen.getByRole("button", { name: "Аккаунт" }));
    await emailForm(user);
    await user.click(screen.getByRole("button", { name: "Войти" }));
    const link = await screen.findByRole("button", { name: "Связать текущие локальные данные с аккаунтом" });
    expect(screen.getAllByText(/student@example.test/).length).toBeGreaterThan(0);
    await user.click(link);
    await screen.findByText("Открыт локальный профиль аккаунта.");
    await user.click(screen.getByRole("button", { name: "Задачи" }));
    expect(await screen.findByText("Локальная задача аккаунта")).toBeTruthy();
    await act(async () => finishOld([task("Запоздавшая задача прежнего профиля")]));
    expect(screen.queryByText("Запоздавшая задача прежнего профиля")).toBeNull();
    expect(ipc).toHaveBeenCalledWith("list_tasks", { profileRevision: 1 });
    expect(ipc).toHaveBeenCalledWith("get_study_preferences", { profileRevision: 1 });

    await user.click(screen.getByRole("button", { name: "Аккаунт" }));
    await user.click(screen.getByRole("button", { name: "Выйти" }));
    await screen.findByText("Локальный выход выполнен. Завершить сессию на сервере не удалось.");
    await user.click(screen.getByRole("button", { name: "Задачи" }));
    expect(await screen.findByText("Новая гостевая задача")).toBeTruthy();
    expect(screen.queryByText("Локальная задача аккаунта")).toBeNull();
  });

  it("preserves offline account data and asks Rust to refresh when connectivity returns", async () => {
    status = { ...linked, phase: "offline_local" };
    handlers.refresh_auth_session = () => status = linked;
    const user = await start();
    await screen.findByText("Локальный профиль доступен. Облачная сессия сейчас не подтверждена.");
    await user.click(screen.getByRole("button", { name: "Задачи" }));
    expect(await screen.findByText("Локальная задача аккаунта")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Аккаунт" }));
    fireEvent(window, new Event("online"));
    expect(await screen.findByText("Облачная сессия подтверждена.")).toBeTruthy();
    expect(ipc).toHaveBeenCalledWith("refresh_auth_session");
  });

  it("retries a busy lease and restores a saved session without user interaction", async () => {
    vi.useFakeTimers();
    status = { ...linked, phase: "busy", email: null };
    handlers.refresh_auth_session = () => status = linked;
    render(<AppShell />);
    fireEvent.click(screen.getByRole("button", { name: "Аккаунт" }));
    await act(async () => {});
    expect(screen.getByText("Облачная сессия используется другим экземпляром FlowState.")).toBeTruthy();
    await act(async () => { await vi.advanceTimersByTimeAsync(2_000); });
    expect(ipc).not.toHaveBeenCalledWith("refresh_auth_session");

    status = { ...linked, phase: "checking", email: null };
    await act(async () => { await vi.advanceTimersByTimeAsync(2_000); });
    expect(ipc.mock.calls.filter(([command]) => command === "refresh_auth_session")).toEqual([["refresh_auth_session"]]);
    expect(screen.getByText("Облачная сессия подтверждена.")).toBeTruthy();
    expect(screen.getByText("student@example.test")).toBeTruthy();
  });

  it("replaces account data when a busy instance detects sign-out elsewhere", async () => {
    vi.useFakeTimers();
    status = { ...linked, phase: "busy", email: null };
    let finishGuest!: (tasks: Task[]) => void;
    handlers.list_tasks = (args) => args?.profileRevision === 2
      ? new Promise<Task[]>((resolve) => { finishGuest = resolve; })
      : [task("Локальная задача аккаунта")];

    render(<AppShell />);
    fireEvent.click(screen.getByRole("button", { name: "Задачи" }));
    await act(async () => {});
    expect(screen.getByText("Локальная задача аккаунта")).toBeTruthy();

    status = { ...guest, phase: "busy", profileRevision: 2 };
    await act(async () => { await vi.advanceTimersByTimeAsync(2_000); });
    expect(screen.queryByText("Локальная задача аккаунта")).toBeNull();
    expect(ipc).toHaveBeenCalledWith("get_study_preferences", { profileRevision: 2 });
    await act(async () => finishGuest([task("Гостевая задача после выхода")]));
    expect(screen.getByText("Гостевая задача после выхода")).toBeTruthy();

    status = { ...guest, profileRevision: 2 };
    await act(async () => { await vi.advanceTimersByTimeAsync(2_000); });
    expect(screen.getByText("Гостевая задача после выхода")).toBeTruthy();
    expect(ipc).not.toHaveBeenCalledWith("refresh_auth_session");
  });

  it("hides rejected task and preference snapshots until a newer revision arrives", async () => {
    vi.useFakeTimers();
    status = { ...linked, phase: "busy", email: null };
    let changed = false;
    handlers.list_tasks = (args) => {
      if (args?.profileRevision === 2) return [task("Задача актуального профиля")];
      if (changed) throw { code: "profile_changed" };
      return [task("Задача прежнего профиля")];
    };

    render(<AppShell />);
    fireEvent.click(screen.getByRole("button", { name: "Задачи" }));
    await act(async () => {});
    expect(screen.getByText("Задача прежнего профиля")).toBeTruthy();

    changed = true;
    fireEvent.click(screen.getByRole("button", { name: "Обновить список" }));
    await act(async () => {});
    expect(screen.queryByText("Задача прежнего профиля")).toBeNull();
    expect(screen.getByText("Загрузка локального профиля…")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Настройки" }));
    expect(screen.getByText("Загрузка локального профиля…")).toBeTruthy();

    status = { ...guest, phase: "busy", profileRevision: 2 };
    await act(async () => { await vi.advanceTimersByTimeAsync(2_000); });
    expect(ipc).toHaveBeenCalledWith("get_study_preferences", { profileRevision: 2 });
    fireEvent.click(screen.getByRole("button", { name: "Задачи" }));
    expect(screen.getByText("Задача актуального профиля")).toBeTruthy();
    expect(screen.queryByText("Задача прежнего профиля")).toBeNull();
  });
});
