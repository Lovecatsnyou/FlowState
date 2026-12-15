import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AppShell } from "../src/components/layout/AppShell";
import * as planner from "../src/domain/planning/planner";
import { defaultPreferences, type StudyPreferences } from "../src/domain/planning/study-preferences";
import type { Task, TaskFields } from "../src/domain/task";

const ipc = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: ipc }));

const today = "2026-12-05";
const tomorrow = "2026-12-06";
type User = ReturnType<typeof userEvent.setup>;
let rows: Task[];
let preferences: StudyPreferences;
let preferencesUnavailable: boolean;

function task(title: string, values: Partial<Task> = {}): Task {
  return {
    id: title, title, subject: "Математика", deadline: today, estimatedMinutes: 120,
    priority: "Средний", status: "pending", createdAt: 1, updatedAt: 1, ...values,
  };
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 5, 12));
  rows = [];
  preferences = { ...defaultPreferences };
  preferencesUnavailable = false;
  ipc.mockReset().mockImplementation(async (command: string, args: { id?: string; input?: unknown } = {}) => {
    switch (command) {
      case "get_database_status": return { storage: "sqlite", state: "ready", schemaVersion: 1 };
      case "list_tasks": return [...rows];
      case "get_study_preferences":
        if (preferencesUnavailable) throw { code: "database_unavailable" };
        return preferences;
      case "save_study_preferences":
        preferences = args.input as StudyPreferences;
        return preferences;
      case "create_task": {
        const created = task("created", args.input as TaskFields);
        rows = [...rows, created];
        return created;
      }
      case "update_task": {
        const saved = rows.find((row) => row.id === args.id);
        if (!saved) throw { code: "task_not_found" };
        const updated = { ...saved, ...args.input as Partial<TaskFields> };
        rows = rows.map((row) => row.id === saved.id ? updated : row);
        return updated;
      }
      case "delete_task":
        rows = rows.filter((row) => row.id !== args.id);
        return args.id;
      default: throw new Error("Unexpected command " + command);
    }
  });
  Object.defineProperties(HTMLDialogElement.prototype, {
    showModal: { configurable: true, value(this: HTMLDialogElement) { this.setAttribute("open", ""); } },
    close: { configurable: true, value(this: HTMLDialogElement) { this.removeAttribute("open"); } },
  });
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

async function start(initial: Task[] = []) {
  rows = initial;
  const user = userEvent.setup();
  render(<AppShell />);
  return user;
}

async function navigate(user: User, name: string) {
  const sidebar = within(screen.getByRole("navigation", { name: "Основная навигация" }));
  await user.click(sidebar.getByRole("button", { name }));
}

function count(label: string) {
  return screen.getByText(label).parentElement?.querySelector("dd")?.textContent;
}

function scheduleTotals() {
  const totals = screen.getByLabelText("Запланированное и доступное время");
  return totals.textContent;
}

async function jumpTo(user: User, date: string) {
  const input = screen.getByRole("textbox", { name: "Перейти к дате" });
  await user.clear(input);
  await user.type(input, date);
  await user.click(screen.getByRole("button", { name: "Перейти" }));
}

describe("Dashboard", () => {
  it("открывается первым и показывает реальную пустую базу", async () => {
    await start();
    expect(screen.getByRole("heading", { name: "Главная" })).toBeTruthy();
    await screen.findByText("Ближайших дедлайнов нет.");
    expect(count("Всего задач")).toBe("0");
    expect(screen.getByText("Занятий нет.")).toBeTruthy();
    expect(screen.getByText("Нераспределённых минут нет.")).toBeTruthy();
  });

  it("вычисляет счётчики, ближайшие дедлайны и нагрузку по индивидуальному лимиту", async () => {
    preferences = { ...preferences, saturday: 0, sunday: 100 };
    await start([
      task("В срок"), task("В работе", { status: "in_progress", deadline: tomorrow, estimatedMinutes: 51 }),
      task("Просроченная", { deadline: "2026-12-04" }),
      task("Готовая", { status: "completed", estimatedMinutes: 2_000 }),
    ]);
    const upcoming = await screen.findByRole("list", { name: "Ближайшие дедлайны" });
    expect(within(upcoming).getAllByRole("listitem").map((item) => item.querySelector("strong")?.textContent))
      .toEqual(["В срок", "В работе"]);
    expect(["Всего задач", "Ожидают", "В процессе", "Выполнено", "Просрочено"].map(count))
      .toEqual(["4", "2", "1", "1", "1"]);
    const load = within(screen.getByRole("list", { name: "Нагрузка по дедлайнам" })).getAllByRole("listitem");
    expect(load).toHaveLength(7);
    expect(load[0].textContent).toContain("120 / 0 мин");
    expect(load[0].textContent).toContain("Высокая");
    expect(load[1].textContent).toContain("51 / 100 мин");
    expect(load[1].textContent).toContain("Средняя");
  });

  it("отражает создание, частичное редактирование и удаление в едином снимке", async () => {
    const user = await start();
    await navigate(user, "Задачи");
    await user.click(await screen.findByRole("button", { name: "Новая задача" }));
    const create = within(screen.getByRole("dialog"));
    await user.type(create.getByLabelText("Название"), "Конспект");
    await user.type(create.getByLabelText("Предмет"), "История");
    fireEvent.change(create.getByLabelText("Дедлайн"), { target: { value: "05-12-2026" } });
    await user.click(create.getByRole("button", { name: "Создать задачу" }));
    await screen.findByRole("heading", { name: "Конспект" });

    await navigate(user, "Главная");
    expect(count("Всего задач")).toBe("1");
    expect(screen.getByRole("list", { name: "Запланированные занятия" }).textContent).toContain("Конспект60");

    await navigate(user, "Задачи");
    await user.click(screen.getByRole("button", { name: "Редактировать: Конспект" }));
    const edit = within(screen.getByRole("dialog"));
    fireEvent.change(edit.getByLabelText("Время (мин)"), { target: { value: "75" } });
    fireEvent.change(edit.getByLabelText("Дедлайн"), { target: { value: "06-12-2026" } });
    await user.click(edit.getByRole("button", { name: "Сохранить изменения" }));
    await screen.findByText("75 мин");
    await navigate(user, "Главная");
    expect(within(screen.getByRole("list", { name: "Нагрузка по дедлайнам" })).getAllByRole("listitem")[1].textContent)
      .toContain("75 / 180 мин");

    await navigate(user, "Задачи");
    await user.click(screen.getByRole("button", { name: "Удалить: Конспект" }));
    await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Удалить задачу" }));
    await screen.findByRole("heading", { name: "Пока нет задач" });
    await navigate(user, "Главная");
    expect(count("Всего задач")).toBe("0");
  });
});

describe("календарь и планировщик", () => {
  it("переключает месяцы через Новый год и возвращается к сегодняшнему дню", async () => {
    const user = await start();
    await navigate(user, "Календарь");
    const grid = await screen.findByRole("table", { name: "декабрь 2026" });
    expect(within(grid).getAllByRole("columnheader")[0].getAttribute("aria-label")).toBe("Понедельник");
    const current = within(grid).getByRole("button", { name: /^05-12-2026/ });
    expect(current.getAttribute("aria-current")).toBe("date");
    expect(current.getAttribute("aria-pressed")).toBe("true");
    await user.click(screen.getByRole("button", { name: "Следующий месяц" }));
    expect(screen.getByRole("table", { name: "январь 2027" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Предыдущий месяц" }));
    expect(screen.getByRole("table", { name: "декабрь 2026" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Сегодня" }));
    expect(screen.getByRole("heading", { name: /Выбранный день · 05-12-2026/ })).toBeTruthy();
  });

  it("показывает дедлайн и части работы в разных календарных днях", async () => {
    preferences = { ...preferences, saturday: 60, sunday: 90 };
    const user = await start([task("Курсовая", { deadline: tomorrow, subject: "Физика", priority: "Высокий" })]);
    await navigate(user, "Календарь");
    const sessions = await screen.findByRole("list", { name: "Запланированные занятия" });
    expect(sessions.textContent).toContain("Курсовая60 мин");
    expect(screen.getByText("Дедлайнов на этот день нет.")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: /^06-12-2026 · Дедлайнов 1 · Учебных сессий 1/ }));
    const deadlines = screen.getByRole("list", { name: "Задачи с дедлайном" });
    expect(within(deadlines).getByText("Курсовая")).toBeTruthy();
    expect(within(deadlines).getByText("Физика")).toBeTruthy();
    expect(within(deadlines).getByText("Новая · Высокий")).toBeTruthy();
    expect(screen.getByRole("list", { name: "Запланированные занятия" }).textContent).toContain("Курсовая60 мин");
    expect(scheduleTotals()).toContain("Свободно30 мин");
  });

  it("оставляет далёкие дедлайны доступными без сведений о свободном времени", async () => {
    const user = await start([task("Дальний дедлайн", { deadline: "9999-12-31" })]);
    await navigate(user, "Календарь");
    await screen.findByRole("table");
    await jumpTo(user, "31-02-2028");
    expect(screen.getByRole("alert").textContent).toContain("ДД-ММ-ГГГГ");
    await jumpTo(user, "29-02-2028");
    expect(screen.getByRole("heading", { name: "Выбранный день · 29-02-2028" })).toBeTruthy();
    await jumpTo(user, "31-12-9999");
    expect(screen.getByRole("table", { name: "декабрь 9999" })).toBeTruthy();
    expect((screen.getByRole("button", { name: "Следующий месяц" }) as HTMLButtonElement).disabled).toBe(true);
    expect(within(screen.getByRole("list", { name: "Задачи с дедлайном" })).getByText("Дальний дедлайн")).toBeTruthy();
    expect(screen.getByText(/Учебный план после .* не рассчитан/)).toBeTruthy();
    expect(screen.queryByText("Свободно")).toBeNull();
  });

  it("переключает недели и ограничивает последнюю неделю горизонтом", async () => {
    preferences = { monday: 1, tuesday: 1, wednesday: 1, thursday: 1, friday: 1, saturday: 1, sunday: 1 };
    const user = await start([task("Длинная", { deadline: "9999-12-31", estimatedMinutes: 2_147_483_647 })]);
    await navigate(user, "Планировщик");
    const week = await screen.findByRole("list", { name: "План по дням" });
    expect(within(week).getAllByText("План 1 из 1 мин")).toHaveLength(7);
    expect(screen.getByText(/За пределами горизонта планирования · 2147483281 мин/)).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Следующая неделя" }));
    expect(within(week).getByText("12-12-2026")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Предыдущая неделя" }));
    expect(within(week).getByText("05-12-2026")).toBeTruthy();
    const next = screen.getByRole("button", { name: "Следующая неделя" }) as HTMLButtonElement;
    for (let weekIndex = 0; weekIndex < 52; weekIndex += 1) fireEvent.click(next);
    expect(next.disabled).toBe(true);
    expect(week.children).toHaveLength(2);
    expect(within(week).getByText("05-12-2027")).toBeTruthy();
    expect(within(week).queryByText("06-12-2027")).toBeNull();
  });

  it("при нулевой доступности сохраняет весь остаток и причину", async () => {
    preferences = { monday: 0, tuesday: 0, wednesday: 0, thursday: 0, friday: 0, saturday: 0, sunday: 0 };
    const user = await start([task("Без окна")]);
    await navigate(user, "Планировщик");
    expect(await screen.findByText(/Не хватает доступного времени · 120 мин/)).toBeTruthy();
    expect(screen.getAllByText("План 0 из 0 мин")).toHaveLength(7);
    expect(screen.queryByRole("list", { name: "Запланированные занятия" })).toBeNull();
  });
});

describe("общие расчёты и IPC", () => {
  it("обновляет все представления после сохранения доступности и выполнения задачи", async () => {
    const user = await start([task("До вечера")]);
    await screen.findByRole("list", { name: "Запланированные занятия" });
    await navigate(user, "Настройки");
    const saturday = screen.getByLabelText("Суббота");
    await user.clear(saturday);
    await user.type(saturday, "30");
    await user.click(screen.getByRole("button", { name: "Сохранить доступность" }));
    await screen.findByText("Доступность сохранена.");

    await navigate(user, "Главная");
    expect(scheduleTotals()).toContain("Запланировано30 мин");
    await navigate(user, "Календарь");
    expect(scheduleTotals()).toContain("Доступно30 мин");
    await navigate(user, "Планировщик");
    expect(screen.getByText("План 30 из 30 мин")).toBeTruthy();
    expect(screen.getByText(/Не хватает доступного времени · 90 мин/)).toBeTruthy();

    await navigate(user, "Задачи");
    await user.selectOptions(screen.getByLabelText("Статус: До вечера"), "completed");
    await navigate(user, "Планировщик");
    expect(screen.getByText("План 0 из 30 мин")).toBeTruthy();
    expect(screen.getByText("Нераспределённых минут нет.")).toBeTruthy();
  });

  it("показывает ошибку IPC без расчёта на подставных данных, затем перечитывает оба источника", async () => {
    preferencesUnavailable = true;
    const user = await start([task("Локальная задача")]);
    expect((await screen.findByRole("alert")).textContent).toContain("SQLite недоступна");
    expect(screen.queryByText("План на сегодня")).toBeNull();
    expect(screen.queryByText("Всего задач")).toBeNull();
    preferencesUnavailable = false;
    await user.click(screen.getByRole("button", { name: "Повторить загрузку" }));
    await screen.findByText("План на сегодня");
    for (const command of ["list_tasks", "get_study_preferences"]) {
      expect(ipc.mock.calls.filter(([name]) => name === command)).toHaveLength(2);
    }
    expect(count("Всего задач")).toBe("1");
  });

  it("переиспользует расчёт при навигации и выборе даты", async () => {
    const compute = vi.spyOn(planner, "buildStudyPlan");
    const user = await start([task("Задача")]);
    await screen.findByText("План на сегодня");
    await navigate(user, "Календарь");
    await user.click(screen.getByRole("button", { name: "Следующий месяц" }));
    await navigate(user, "Планировщик");
    await user.click(screen.getByRole("button", { name: "Следующая неделя" }));
    await navigate(user, "Главная");
    expect(compute).toHaveBeenCalledTimes(1);
  });
});
