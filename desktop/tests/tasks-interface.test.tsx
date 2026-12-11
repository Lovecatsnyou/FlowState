import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { AppShell } from "../src/components/layout/AppShell";
import { planningHorizonDays } from "../src/domain/planning/planner";
import { defaultDailyMinutes, defaultPreferences, weekdays, type StudyPreferences } from "../src/domain/planning/study-preferences";
import { todayKey } from "../src/domain/planning/task-calendar";
import type { Task } from "../src/domain/task";

const ipc = vi.hoisted(() => vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>());
vi.mock("@tauri-apps/api/core", () => ({ invoke: ipc }));

const algebra: Task = {
  id: "00000000-0000-4000-8000-000000000001",
  title: "Задачи по алгебре",
  subject: "Математика",
  deadline: "2026-03-08",
  estimatedMinutes: 45,
  priority: "Средний",
  status: "pending",
  createdAt: 100,
  updatedAt: 100,
};

const report: Task = {
  ...algebra,
  id: "00000000-0000-4000-8000-000000000002",
  title: "Лабораторный отчёт",
  subject: "Физика",
  deadline: "2026-04-04",
  estimatedMinutes: 90,
  priority: "Высокий",
  status: "in_progress",
  createdAt: 200,
  updatedAt: 200,
};

const completed: Task = {
  ...algebra,
  id: "00000000-0000-4000-8000-000000000003",
  title: "Прочитать статью",
  subject: "История",
  deadline: "2026-03-09",
  estimatedMinutes: 35,
  priority: "Низкий",
  status: "completed",
  createdAt: 300,
  updatedAt: 300,
};

const list = vi.fn<() => Promise<Task[]>>();
const create = vi.fn<() => Promise<Task>>();
const update = vi.fn<() => Promise<Task>>();
const remove = vi.fn<() => Promise<string>>();
const loadPreferences = vi.fn<() => Promise<StudyPreferences>>();
const savePreferences = vi.fn<(input: StudyPreferences) => Promise<StudyPreferences>>();

beforeAll(() => {
  // jsdom provides the element but does not implement the modal top layer.
  Object.defineProperties(HTMLDialogElement.prototype, {
    showModal: { configurable: true, value(this: HTMLDialogElement) { this.setAttribute("open", ""); } },
    close: { configurable: true, value(this: HTMLDialogElement) { this.removeAttribute("open"); } },
  });
});

beforeEach(() => {
  list.mockReset().mockResolvedValue([]);
  create.mockReset().mockResolvedValue(algebra);
  update.mockReset().mockResolvedValue(algebra);
  remove.mockReset().mockResolvedValue(algebra.id);
  loadPreferences.mockReset().mockResolvedValue({ ...defaultPreferences });
  savePreferences.mockReset().mockImplementation(async (input) => input);
  ipc.mockReset().mockImplementation(async (command, args) => {
    switch (command) {
      case "get_database_status": return { storage: "sqlite", state: "ready", schemaVersion: 1 };
      case "get_app_info": return { name: "FlowState", version: "0.1.0", os: "linux", arch: "x86_64" };
      case "list_tasks": return list();
      case "create_task": return create();
      case "update_task": return update();
      case "delete_task": return remove();
      case "get_study_preferences": return loadPreferences();
      case "get_notification_settings": return { enabled: false, deadlines: true, leadDays: 1,
        overdue: true, dailyPlan: true, dailyTime: "09:00", workload: true, showTitles: false };
      case "get_notification_status": return "available";
      case "get_notification_inputs": return null;
      case "save_study_preferences": return savePreferences(args?.input as StudyPreferences);
      default: throw new Error("Unexpected command: " + command);
    }
  });
});

afterEach(cleanup);

function calls(command: string) {
  return ipc.mock.calls.filter(([name]) => name === command);
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

function listTitles() {
  const taskList = within(screen.getByRole("list", { name: "Список задач" }));
  return taskList.getAllByRole("heading", { level: 2 }).map((node) => node.textContent);
}

async function start(tasks: Task[] = []) {
  list.mockResolvedValue(tasks);
  const user = userEvent.setup();
  render(<AppShell />);
  await user.click(screen.getByRole("button", { name: "Задачи" }));
  if (tasks.length) await screen.findByRole("list", { name: "Список задач" });
  else await screen.findByRole("heading", { name: "Пока нет задач" });
  return user;
}

async function fillNewTask(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "Новая задача" }));
  const dialog = within(screen.getByRole("dialog", { name: "Новая задача" }));
  await user.type(dialog.getByLabelText("Название"), " Алгебра ");
  await user.type(dialog.getByLabelText("Предмет"), " Математика ");
  fireEvent.change(dialog.getByLabelText("Дедлайн"), { target: { value: "2026-03-08" } });
  const minutes = dialog.getByLabelText("Время (мин)");
  await user.clear(minutes);
  await user.type(minutes, "45");
  return dialog;
}

describe("Экран задач", () => {
  it("открывает задачи по умолчанию и показывает подтверждённый пустой список", async () => {
    await start();
    expect(screen.getByRole("button", { name: "Задачи" }).getAttribute("aria-current")).toBe("page");
    expect(within(screen.getByRole("list", { name: "Сводка по задачам" })).getAllByText("0")).toHaveLength(3);
    expect(screen.queryByRole("list", { name: "Список задач" })).toBeNull();
  });

  it("показывает фактические поля, даты и показатели", async () => {
    await start([algebra, report, completed]);
    expect(screen.getByText("Математика")).toBeTruthy();
    expect(screen.getByText("45 мин")).toBeTruthy();
    expect(screen.getByText("08.03.2026").getAttribute("datetime")).toBe("2026-03-08");
    expect((screen.getByLabelText<HTMLSelectElement>("Приоритет: Задачи по алгебре")).value).toBe("Средний");
    const summary = within(screen.getByRole("list", { name: "Сводка по задачам" }));
    expect(summary.getByText("3")).toBeTruthy();
    expect(summary.getAllByText("1")).toHaveLength(2);
  });

  it("сохраняет созданную задачу через IPC и показывает ответ Rust", async () => {
    create.mockResolvedValue({ ...algebra, title: "Сохранённая задача" });
    const user = await start();
    const dialog = await fillNewTask(user);
    await user.click(dialog.getByRole("button", { name: "Создать задачу" }));
    await screen.findByRole("heading", { name: "Сохранённая задача" });
    expect(calls("create_task")).toEqual([["create_task", { input: {
      title: "Алгебра", subject: "Математика", deadline: "2026-03-08",
      estimatedMinutes: 45, priority: "Средний", status: "pending",
    } }]]);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Новая задача" }));
  });

  it("при редактировании передаёт только изменённые поля", async () => {
    update.mockResolvedValue({ ...algebra, title: "Алгебра 2", deadline: "2026-03-09" });
    const user = await start([algebra]);
    await user.click(screen.getByRole("button", { name: "Редактировать: Задачи по алгебре" }));
    const dialog = within(screen.getByRole("dialog", { name: "Редактирование задачи" }));
    expect(dialog.getByLabelText<HTMLInputElement>("Дедлайн").value).toBe("2026-03-08");
    await user.clear(dialog.getByLabelText("Название"));
    await user.type(dialog.getByLabelText("Название"), "Алгебра 2");
    fireEvent.change(dialog.getByLabelText("Дедлайн"), { target: { value: "2026-03-09" } });
    await user.click(dialog.getByRole("button", { name: "Сохранить изменения" }));
    await screen.findByRole("heading", { name: "Алгебра 2" });
    expect(calls("update_task")).toEqual([["update_task", { id: algebra.id, input: { title: "Алгебра 2", deadline: "2026-03-09" } }]]);
    expect(screen.getByText("Математика")).toBeTruthy();
  });

  it("отклоняет пустое обновление без вызова IPC", async () => {
    const user = await start([algebra]);
    await user.click(screen.getByRole("button", { name: "Редактировать: Задачи по алгебре" }));
    await user.click(screen.getByRole("button", { name: "Сохранить изменения" }));
    expect(screen.getByRole("alert").textContent).toContain("Измените хотя бы одно поле");
    expect(calls("update_task")).toHaveLength(0);
  });

  it("быстро меняет статус и приоритет отдельными патчами", async () => {
    const user = await start([algebra]);
    update.mockResolvedValueOnce({ ...algebra, status: "completed" })
      .mockResolvedValueOnce({ ...algebra, status: "completed", priority: "Высокий" });
    const status = screen.getByLabelText<HTMLSelectElement>("Статус: Задачи по алгебре");
    const priority = screen.getByLabelText<HTMLSelectElement>("Приоритет: Задачи по алгебре");
    await user.selectOptions(status, "completed");
    await waitFor(() => expect(status.value).toBe("completed"));
    await user.selectOptions(priority, "Высокий");
    await waitFor(() => expect(priority.value).toBe("Высокий"));
    expect(calls("update_task")).toEqual([
      ["update_task", { id: algebra.id, input: { status: "completed" } }],
      ["update_task", { id: algebra.id, input: { priority: "Высокий" } }],
    ]);
  });

  it("удаляет только после подтверждения из Rust", async () => {
    const deletion = deferred<string>();
    remove.mockReturnValue(deletion.promise);
    const user = await start([algebra]);
    await user.click(screen.getByRole("button", { name: "Удалить: Задачи по алгебре" }));
    expect(screen.getByRole("dialog", { name: "Удалить задачу?" })).toBeTruthy();
    expect(calls("delete_task")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Удалить задачу" }));
    expect(screen.getByRole("heading", { name: algebra.title })).toBeTruthy();
    expect(calls("delete_task")).toEqual([["delete_task", { id: algebra.id }]]);
    await act(async () => deletion.resolve(algebra.id));
    await screen.findByRole("heading", { name: "Пока нет задач" });
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Новая задача" }));
  });

  it("отменяет удаление и возвращает фокус", async () => {
    const user = await start([algebra]);
    const trigger = screen.getByRole("button", { name: "Удалить: Задачи по алгебре" });
    await user.click(trigger);
    await user.click(screen.getByRole("button", { name: "Отмена" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(trigger);
    expect(calls("delete_task")).toHaveLength(0);
  });

  it("закрывает форму по системному событию Escape", async () => {
    const user = await start();
    const opener = screen.getByRole("button", { name: "Новая задача" });
    await user.click(opener);
    fireEvent(screen.getByRole("dialog"), new Event("cancel", { bubbles: true, cancelable: true }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("ищет по названию и предмету без учёта регистра", async () => {
    const user = await start([algebra, report]);
    const search = screen.getByRole("searchbox", { name: "Поиск задач" });
    await user.type(search, "АЛГЕБР");
    expect(listTitles()).toEqual([algebra.title]);
    await user.clear(search);
    await user.type(search, "фИзИк");
    expect(listTitles()).toEqual([report.title]);
    expect(calls("list_tasks")).toHaveLength(1);
  });

  it("ограничивает отрисовку задач и ищет по всем страницам", async () => {
    const titles = Array.from({ length: 81 }, (_, index) => {
      const suffix = String(index).padStart(12, "0");
      return { ...algebra, id: `00000000-0000-4000-8000-${suffix}`, title: `Запись ${suffix}` };
    });
    const visibleTitles = () => Array.from(
      screen.getByRole("list", { name: "Список задач" }).querySelectorAll("h2"),
      (heading) => heading.textContent,
    );
    await start(titles);
    expect(visibleTitles()).toEqual(titles.slice(0, 40).map((task) => task.title));

    fireEvent.click(screen.getByRole("button", { name: "Следующая" }));
    expect(visibleTitles()).toEqual(titles.slice(40, 80).map((task) => task.title));
    fireEvent.click(screen.getByRole("button", { name: "Следующая" }));
    expect(visibleTitles()).toEqual(titles.slice(80).map((task) => task.title));

    const search = screen.getByRole("searchbox", { name: "Поиск задач" });
    fireEvent.change(search, { target: { value: titles[0].title } });
    expect(visibleTitles()).toEqual([titles[0].title]);
    fireEvent.change(search, { target: { value: "" } });
    expect(visibleTitles()).toEqual(titles.slice(0, 40).map((task) => task.title));
  });

  it("сочетает фильтры по статусу и приоритету", async () => {
    const user = await start([algebra, report, completed]);
    await user.selectOptions(screen.getByRole("combobox", { name: "Фильтр по статусу" }), "in_progress");
    expect(listTitles()).toEqual([report.title]);
    await user.selectOptions(screen.getByRole("combobox", { name: "Фильтр по приоритету" }), "Низкий");
    expect(screen.getByText("Задачи не найдены")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Сбросить фильтры" }));
    expect(listTitles()).toEqual([algebra.title, completed.title, report.title]);
  });

  it("сортирует по дедлайну, приоритету и времени создания", async () => {
    const user = await start([report, completed, algebra]);
    expect(listTitles()).toEqual([algebra.title, completed.title, report.title]);
    const sorting = screen.getByRole("combobox", { name: "Сортировка" });
    await user.selectOptions(sorting, "priority");
    expect(listTitles()).toEqual([report.title, algebra.title, completed.title]);
    await user.selectOptions(sorting, "created");
    expect(listTitles()).toEqual([completed.title, report.title, algebra.title]);
  });

  it("показывает ошибку валидации и фокусируется на первом поле", async () => {
    const user = await start();
    await user.click(screen.getByRole("button", { name: "Новая задача" }));
    const dialog = within(screen.getByRole("dialog"));
    await user.click(dialog.getByRole("button", { name: "Создать задачу" }));
    expect(dialog.getByText("Укажите название задачи.")).toBeTruthy();
    expect(document.activeElement).toBe(dialog.getByLabelText("Название"));
    expect(calls("create_task")).toHaveLength(0);
  });

  it.each([
    [{ code: "database_unavailable" }, "Локальная база SQLite недоступна."],
    [{ code: "profile_unavailable" }, "Не удалось определить локальный профиль."],
    [new Error("/private/path"), "Не удалось связаться с FlowState. Повторите попытку."],
  ])("показывает ошибку чтения отдельно от пустого списка", async (failure, message) => {
    const user = userEvent.setup();
    list.mockRejectedValueOnce(failure);
    render(<AppShell />);
    await user.click(screen.getByRole("button", { name: "Задачи" }));
    expect((await screen.findByRole("alert")).textContent).toContain(message);
    expect(screen.queryByText("Пока нет задач")).toBeNull();
    expect(screen.queryByText("/private/path")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Повторить загрузку" }));
    await screen.findByText("Пока нет задач");
  });

  it("сохраняет содержимое диалога при ошибке IPC", async () => {
    create.mockRejectedValueOnce({ code: "storage_error" });
    const user = await start();
    const dialog = await fillNewTask(user);
    await user.click(dialog.getByRole("button", { name: "Создать задачу" }));
    expect((await dialog.findByRole("alert")).textContent).toContain("Не удалось выполнить операцию с SQLite");
    expect(dialog.getByLabelText<HTMLInputElement>("Название").value).toBe(" Алгебра ");
    expect(dialog.getByLabelText<HTMLInputElement>("Дедлайн").value).toBe("2026-03-08");
    expect(dialog.getByLabelText<HTMLInputElement>("Время (мин)").value).toBe("45");
  });

  it("сохраняет ввод, если редактируемая задача исчезла", async () => {
    update.mockRejectedValueOnce({ code: "task_not_found" });
    const user = await start([algebra]);
    await user.click(screen.getByRole("button", { name: "Редактировать: Задачи по алгебре" }));
    const dialog = within(screen.getByRole("dialog"));
    const title = dialog.getByLabelText<HTMLInputElement>("Название");
    await user.type(title, "!");
    await user.click(dialog.getByRole("button", { name: "Сохранить изменения" }));
    expect((await dialog.findByRole("alert")).textContent).toContain("Задача больше не доступна");
    expect(title.value).toBe(algebra.title + "!");
  });

  it("блокирует повторное сохранение до завершения запроса", async () => {
    const result = deferred<Task>();
    create.mockReturnValue(result.promise);
    const user = await start();
    const dialog = await fillNewTask(user);
    const submit = dialog.getByRole("button", { name: "Создать задачу" }) as HTMLButtonElement;
    const form = submit.form!;
    act(() => {
      fireEvent.submit(form);
      fireEvent.submit(form);
    });
    expect(calls("create_task")).toHaveLength(1);
    expect(submit.disabled).toBe(true);
    await act(async () => result.resolve(algebra));
    await screen.findByRole("heading", { name: algebra.title });
    expect(calls("create_task")).toHaveLength(1);
  });

  it("игнорирует ответ старой загрузки после изменения статуса", async () => {
    const stale = deferred<Task[]>();
    const user = await start([algebra]);
    list.mockReturnValueOnce(stale.promise);
    update.mockResolvedValueOnce({ ...algebra, status: "completed" });
    await user.click(screen.getByRole("button", { name: "Обновить список" }));
    const status = screen.getByLabelText<HTMLSelectElement>("Статус: Задачи по алгебре");
    await user.selectOptions(status, "completed");
    await waitFor(() => expect(status.value).toBe("completed"));
    await act(async () => stale.resolve([algebra]));
    expect(status.value).toBe("completed");
    expect(calls("list_tasks")).toHaveLength(2);
  });

  it("сохраняет диагностику в отдельном доступном разделе", async () => {
    const user = await start();
    await user.click(screen.getByRole("button", { name: "Календарь" }));
    expect(screen.getByRole("heading", { name: "Календарь" })).toBeTruthy();
    expect(await screen.findByRole("table")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "О приложении" }));
    await screen.findByText("Rust подключён");
    expect(screen.getByText("Версия схемы SQLite")).toBeTruthy();
  });
});

describe("доступность и расчёт учебного плана", () => {
  it("предлагает оценку при создании и учитывает ручную правку", async () => {
    const user = await start();
    await user.click(screen.getByRole("button", { name: "Новая задача" }));
    const dialog = within(screen.getByRole("dialog"));
    const title = dialog.getByLabelText("Название");
    const minutes = dialog.getByLabelText<HTMLInputElement>("Время (мин)");
    await user.type(title, "Прочитать главу");
    expect(minutes.value).toBe("45");
    await user.clear(title);
    await user.type(title, "Сдать ЛР");
    expect(minutes.value).toBe("120");
    await user.clear(minutes);
    await user.type(minutes, "25");
    await user.clear(title);
    await user.type(title, "Курсовая работа");
    expect(minutes.value).toBe("25");
    await user.type(dialog.getByLabelText("Предмет"), "Физика");
    fireEvent.change(dialog.getByLabelText("Дедлайн"), { target: { value: "2026-03-08" } });
    await user.click(dialog.getByRole("button", { name: "Создать задачу" }));
    expect(calls("create_task")[0]?.[1]).toMatchObject({ input: { estimatedMinutes: 25 } });
  });

  it("сохраняет время существующей задачи при переименовании", async () => {
    const user = await start([algebra]);
    await user.click(screen.getByRole("button", { name: "Редактировать: Задачи по алгебре" }));
    const dialog = within(screen.getByRole("dialog"));
    const title = dialog.getByLabelText("Название");
    await user.clear(title);
    await user.type(title, "Курсовая работа");
    expect(dialog.getByLabelText<HTMLInputElement>("Время (мин)").value).toBe("45");
    await user.click(dialog.getByRole("button", { name: "Сохранить изменения" }));
    expect(calls("update_task")[0]?.[1]).toEqual({ id: algebra.id, input: { title: "Курсовая работа" } });
  });

  it("пересчитывает недельный план с подтверждённой доступностью и обновлённым статусом", async () => {
    const date = new Date();
    const day = weekdays[(date.getDay() + 6) % 7];
    const label = new Intl.DateTimeFormat("ru-RU", { weekday: "long" }).format(date);
    const task = { ...algebra, deadline: todayKey(date), estimatedMinutes: 90 };
    const user = await start([task]);
    await user.click(screen.getByRole("button", { name: "Планировщик" }));
    await screen.findByText("План 90 из 180 мин");

    await user.click(screen.getByRole("button", { name: "Настройки" }));
    const field = screen.getByRole("spinbutton", { name: new RegExp(label, "i") });
    await user.clear(field);
    await user.type(field, "30");
    await user.click(screen.getByRole("button", { name: "Сохранить доступность" }));
    await screen.findByText("Доступность сохранена.");
    expect(calls("save_study_preferences")[0]?.[1]).toEqual({ input: { ...defaultPreferences, [day]: 30 } });

    await user.click(screen.getByRole("button", { name: "Планировщик" }));
    await screen.findByText("План 30 из 30 мин");
    expect(screen.getByText(/Не хватает доступного времени · 60 мин/)).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Задачи" }));
    update.mockResolvedValueOnce({ ...task, status: "completed" });
    await user.selectOptions(screen.getByLabelText("Статус: Задачи по алгебре"), "completed");
    await user.click(screen.getByRole("button", { name: "Планировщик" }));
    await screen.findByText("План 0 из 30 мин");
    expect(screen.getByText("Нераспределённых минут нет.")).toBeTruthy();
  });

  it("показывает границу расчёта и остаток отдельно от нехватки времени", async () => {
    const user = await start([{
      ...algebra,
      deadline: "9999-12-31",
      estimatedMinutes: planningHorizonDays * defaultDailyMinutes + 37,
    }]);
    await user.click(screen.getByRole("button", { name: "Планировщик" }));
    expect(await screen.findByText(/Горизонт автоматического расчёта заканчивается/)).toBeTruthy();
    expect(await screen.findByText(/За пределами горизонта планирования · 37 мин/)).toBeTruthy();
    expect(screen.queryByText(/Не хватает доступного времени/)).toBeNull();
  });

  it("показывает ошибку IPC, повторяет чтение и сохраняет черновик при ошибке записи", async () => {
    loadPreferences.mockRejectedValueOnce({ code: "database_unavailable" });
    savePreferences.mockRejectedValueOnce({ code: "storage_error" });
    const user = await start();
    await user.click(screen.getByRole("button", { name: "Настройки" }));
    expect((await screen.findByRole("alert")).textContent).toContain("SQLite недоступна");
    await user.click(screen.getByRole("button", { name: "Повторить загрузку" }));
    const monday = await screen.findByLabelText<HTMLInputElement>("Понедельник");
    await user.clear(monday);
    await user.type(monday, "721");
    await user.click(screen.getByRole("button", { name: "Сохранить доступность" }));
    expect((await screen.findByRole("alert")).textContent).toContain("от 0 до 720");
    expect(calls("save_study_preferences")).toHaveLength(0);
    await user.clear(monday);
    await user.type(monday, "15");
    await user.click(screen.getByRole("button", { name: "Сохранить доступность" }));
    expect((await screen.findByRole("alert")).textContent).toContain("операцию с SQLite");
    expect(monday.value).toBe("15");
    expect(calls("get_study_preferences")).toHaveLength(2);
  });
});
