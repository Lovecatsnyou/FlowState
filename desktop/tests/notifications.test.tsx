import { act, cleanup, render, renderHook, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { NotificationSettingsForm } from "../src/components/notifications/NotificationSettingsForm";
import type { Task } from "../src/domain/task";
import { createNotificationModel } from "../src/domain/planning/notification-model";
import { defaultPreferences } from "../src/domain/planning/study-preferences";
import { useNotificationModel } from "../src/hooks/useNotificationModel";
import type { NotificationInputs, NotificationSettings } from "../src/services/notifications";

const ipc = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: ipc }));

const defaults: NotificationSettings = {
  enabled: false, deadlines: true, leadDays: 1, overdue: true, dailyPlan: true, dailyTime: "09:00",
  workload: true, showTitles: false,
};
const day = "2026-12-07";
const task: Task = {
  id: "00000000-0000-4000-8000-000000000001", title: "Задача", subject: "История", deadline: day,
  estimatedMinutes: 45, priority: "Средний", status: "pending", createdAt: 1, updatedAt: 1,
};
const input: NotificationInputs = {
  key: { day, profileRevision: 7, inputsRevision: 2 },
  tasks: [task],
  preferences: { ...defaultPreferences, monday: 0 },
};

beforeEach(() => {
  ipc.mockReset().mockImplementation(async (command: string, args?: { input?: NotificationSettings }) => {
    switch (command) {
      case "get_notification_settings": return defaults;
      case "get_notification_status": return "available";
      case "save_notification_settings": return args?.input;
      case "send_test_notification": return;
      default: throw Error(command);
    }
  });
});
afterEach(cleanup);

it("saves explicit opt-in and defaults to private notification content", async () => {
  const saved = vi.fn();
  const user = userEvent.setup();
  render(<NotificationSettingsForm revision={7} onProfileChange={vi.fn()} onSaved={saved} />);
  const enable = await screen.findByRole("checkbox", { name: "Включить уведомления" }) as HTMLInputElement;
  expect(enable.checked).toBe(false);
  expect((screen.getByRole("checkbox", { name: /Показывать названия/ }) as HTMLInputElement).checked).toBe(false);
  await user.click(enable);
  await user.selectOptions(screen.getByLabelText("Период предварительного напоминания"), "3");
  await user.click(screen.getByRole("button", { name: "Сохранить уведомления" }));
  await screen.findByText("Настройки уведомлений сохранены.");
  expect(ipc).toHaveBeenCalledWith("save_notification_settings",
    { profileRevision: 7, input: { ...defaults, enabled: true, leadDays: 3 } });
  expect(saved).toHaveBeenCalledOnce();
});

it("shows system unavailability and keeps the settings form usable", async () => {
  ipc.mockImplementation(async (command: string, args?: { input?: NotificationSettings }) => {
    if (command === "get_notification_settings") return defaults;
    if (command === "save_notification_settings") return args?.input;
    if (command === "get_notification_status") return "unavailable";
    if (command === "send_test_notification") throw "unavailable";
    throw Error(command);
  });
  const user = userEvent.setup();
  render(<NotificationSettingsForm revision={7} onProfileChange={vi.fn()} onSaved={vi.fn()} />);
  await screen.findByText("Служба уведомлений недоступна. Проверьте системные настройки.");
  await user.click(screen.getByRole("button", { name: "Отправить тестовое уведомление" }));
  await screen.findByRole("alert");
  expect(ipc).toHaveBeenCalledWith("send_test_notification", { profileRevision: 7 });
  await user.click(await screen.findByRole("checkbox", { name: "Включить уведомления" }));
  await user.click(screen.getByRole("button", { name: "Сохранить уведомления" }));
  await screen.findByText("Настройки уведомлений сохранены.");
});

it("keeps deadline workload separate from a plan with zero availability", () => {
  expect(createNotificationModel(input)).toMatchObject({
    key: input.key,
    plan: { sessions: 0, minutes: 0, hasUnallocated: true },
    workload: { taskCount: 1, minutes: 45, available: 0 },
  });
  expect(createNotificationModel({ ...input, tasks: [{ ...task, status: "completed" }] })).toEqual({
    key: input.key, plan: { sessions: 0, minutes: 0, hasUnallocated: false }, workload: null,
  });
});

it("publishes only the current profile and regenerates after a later calendar day", async () => {
  const onChange = vi.fn();
  let resolve!: (value: NotificationInputs) => void;
  ipc.mockImplementation((command: string, args?: { profileRevision?: number }) => {
    if (command === "get_notification_inputs" && args?.profileRevision === 7) {
      return new Promise<NotificationInputs>((callback) => { resolve = callback; });
    }
    if (command === "get_notification_inputs" && args?.profileRevision === 8) {
      return Promise.resolve({ ...input, key: { day: "2026-12-08", profileRevision: 8, inputsRevision: 0 } });
    }
    return Promise.resolve();
  });
  const { rerender } = renderHook(({ revision, today }) =>
    useNotificationModel(revision, today, true, 0, undefined, onChange),
    { initialProps: { revision: 7, today: day } });
  await waitFor(() => expect(resolve).toBeTypeOf("function"));
  rerender({ revision: 8, today: "2026-12-08" });
  await act(() => resolve(input));
  await waitFor(() => expect(ipc).toHaveBeenCalledWith("update_notification_model", {
    model: expect.objectContaining({ key: { day: "2026-12-08", profileRevision: 8, inputsRevision: 0 } }),
  }));
  expect(ipc.mock.calls.filter(([name]) => name === "update_notification_model")).toHaveLength(1);
});
