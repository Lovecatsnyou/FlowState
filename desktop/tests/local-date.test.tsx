import { act, cleanup, fireEvent, render, renderHook, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppShell } from "../src/components/layout/AppShell";
import { defaultPreferences } from "../src/domain/planning/study-preferences";
import type { Task } from "../src/domain/task";
import { useLocalDate } from "../src/hooks/useLocalDate";

const ipc = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: ipc }));

async function openPlanner(tasks: Task[]) {
  ipc.mockImplementation(async (command: string) => {
    switch (command) {
      case "get_database_status": return { storage: "sqlite", state: "ready", schemaVersion: 1 };
      case "get_study_preferences": return { ...defaultPreferences };
      case "list_tasks": return tasks;
      default: throw new Error("Unexpected command " + command);
    }
  });
  await act(async () => { render(<AppShell />); });
  fireEvent.click(screen.getByRole("button", { name: "Планировщик" }));
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2026, 11, 5, 23, 59, 59));
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("локальная календарная дата", () => {
  it("обновляется в полночь без событий от окна", () => {
    const { result } = renderHook(() => useLocalDate());
    act(() => vi.advanceTimersByTime(999));
    expect(result.current).toBe("2026-12-05");

    act(() => vi.advanceTimersByTime(1));

    expect(result.current).toBe("2026-12-06");
    expect(vi.getTimerCount()).toBe(1);
  });

  it.each([
    { target: window, event: "focus" },
    { target: document, event: "visibilitychange" },
    { target: document, event: "resume" },
  ])("перечитывает дату по событию $event после пропущенных дней", ({ target, event }) => {
    const { result } = renderHook(() => useLocalDate());
    vi.setSystemTime(new Date(2026, 11, 9, 12));

    act(() => target.dispatchEvent(new Event(event)));

    expect(result.current).toBe("2026-12-09");
    expect(vi.getTimerCount()).toBe(1);
  });

  it("сверяет настенные часы после длительного сна без событий окна", () => {
    vi.setSystemTime(new Date(2026, 11, 5, 12));
    const { result } = renderHook(() => useLocalDate());

    // Wall time moves several days without running callbacks or dispatching lifecycle events.
    vi.setSystemTime(new Date(2026, 11, 9, 7));
    act(() => vi.advanceTimersByTime(59_999));
    expect(result.current).toBe("2026-12-05");

    act(() => vi.advanceTimersByTime(1));
    expect(result.current).toBe("2026-12-09");
    expect(vi.getTimerCount()).toBe(1);
  });

  it("удаляет таймер и подписки при размонтировании", () => {
    const { unmount } = renderHook(() => useLocalDate());
    expect(vi.getTimerCount()).toBe(1);

    unmount();
    expect(vi.getTimerCount()).toBe(0);
    act(() => {
      window.dispatchEvent(new Event("focus"));
      document.dispatchEvent(new Event("visibilitychange"));
      document.dispatchEvent(new Event("resume"));
    });
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe("пересчёт открытого предпросмотра", () => {
  const dueToday: Task = {
    id: "due",
    title: "Задача к полуночи",
    subject: "Математика",
    deadline: "2026-12-05",
    estimatedMinutes: 30,
    priority: "Средний",
    status: "pending",
    createdAt: 1,
    updatedAt: 1,
  };

  it("обновляет неделю, просрочку и границу горизонта при смене дня", async () => {
    const distant: Task = {
      ...dueToday, id: "distant", title: "Дальняя задача",
      deadline: "9999-12-31", estimatedMinutes: 70_000,
    };
    await openPlanner([dueToday, distant]);
    const week = screen.getByRole("list", { name: "Нагрузка и план по дням" });
    expect(within(week).getByText("05.12.2026")).toBeTruthy();
    expect(screen.getByText("05.12.2027")).toBeTruthy();
    expect(screen.getByText(/За пределами горизонта планирования · 4150 мин/)).toBeTruthy();

    act(() => vi.advanceTimersByTime(1_000));

    expect(within(week).queryByText("05.12.2026")).toBeNull();
    expect(within(week).getByText("06.12.2026")).toBeTruthy();
    expect(screen.getByText("06.12.2027")).toBeTruthy();
    expect(screen.getByText(/Дедлайн прошёл · 30 мин/)).toBeTruthy();
    expect(screen.getByText(/За пределами горизонта планирования · 4120 мин/)).toBeTruthy();
  });

  it("прекращает расчёт при переходе за последнюю допустимую дату", async () => {
    vi.setSystemTime(new Date(9999, 11, 31, 23, 59, 59));
    await openPlanner([]);
    expect(screen.getByRole("heading", { name: "Расчёт до конца календарного диапазона" })).toBeTruthy();

    act(() => vi.advanceTimersByTime(1_000));

    expect(within(screen.getByRole("main")).getByRole("status").textContent).toBe("Текущая дата выходит за поддерживаемый календарный диапазон.");
    expect(screen.queryByRole("list", { name: "Нагрузка и план по дням" })).toBeNull();
  });
});
