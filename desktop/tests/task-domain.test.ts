import { expect, it } from "vitest";
import type { Task } from "../src/domain/task";
import { formatDeadline, parseDisplayedDate } from "../src/domain/task-display";
import { initialTaskDraft, validateTaskDraft } from "../src/domain/task-edit";
import { defaultTaskFilters, selectTasks } from "../src/domain/task-filters";

const task: Task = {
  id: "a", title: "A", subject: "A", deadline: "2026-10-25", estimatedMinutes: 60,
  priority: "Средний", status: "pending", createdAt: 100, updatedAt: 100,
};

it("сохраняет тот же календарный день независимо от перехода на зимнее время", () => {
  expect(formatDeadline("2026-10-25")).toBe("25-10-2026");
  expect(formatDeadline("2028-02-29")).toBe("29-02-2028");
});

it("проверяет високосный день и границы длительности", () => {
  const valid = { ...initialTaskDraft(), title: "A", subject: "B", deadline: "29-02-2028", estimatedMinutes: "2147483647" };
  expect(validateTaskDraft(valid)).toMatchObject({ value: { deadline: "2028-02-29" } });
  expect(initialTaskDraft(task).deadline).toBe("25-10-2026");
  expect(parseDisplayedDate("31-12-9999")).toBe("9999-12-31");
  expect(parseDisplayedDate("29.02.2028")).toBe("2028-02-29");
  expect(parseDisplayedDate("29/02/2028")).toBe("2028-02-29");
  for (const draft of [
    { ...valid, deadline: "29-02-2026" },
    { ...valid, deadline: "2028-02-29" },
    { ...valid, deadline: "00-12-2026" },
    { ...valid, estimatedMinutes: "0" },
    { ...valid, estimatedMinutes: "1.5" },
    { ...valid, estimatedMinutes: "2147483648" },
  ]) {
    expect("errors" in validateTaskDraft(draft)).toBe(true);
  }
});

it("использует UUID для устойчивой сортировки без изменения массива", () => {
  const saved = [{ ...task, id: "b" }, task];
  for (const sort of ["created", "priority", "deadline"] as const) {
    expect(selectTasks(saved, { ...defaultTaskFilters, sort }).map((item) => item.id)).toEqual(["a", "b"]);
  }
  expect(saved.map((item) => item.id)).toEqual(["b", "a"]);
});
