import { describe, expect, it, vi } from "vitest";
import { createCalendarPlan as webCalendarPlan } from "../../lib/calendar-plan";
import { buildStudyPlan as webStudyPlan } from "../../lib/planner";
import { estimateTaskMinutes as webEstimate } from "../../lib/task-estimation";
import { analyzeWorkload as webWorkload } from "../../lib/workload";
import { createCalendarPlan } from "../src/domain/planning/calendar-plan";
import { buildStudyPlan, planningHorizonDays, type PlanningTask } from "../src/domain/planning/planner";
import { availableMinutes, defaultPreferences } from "../src/domain/planning/study-preferences";
import * as calendar from "../src/domain/planning/task-calendar";
import { addCalendarDays, calendarWindowEnd, parseDeadline, todayKey } from "../src/domain/planning/task-calendar";
import { estimateTaskMinutes, estimatedTimeAfterTitleChange } from "../src/domain/planning/task-estimation";
import { analyzeWorkload, getWorkloadLevel } from "../src/domain/planning/workload";

const today = "2026-10-05";

function task(id: string, deadline: string, estimatedMinutes: number, overrides: Partial<PlanningTask> = {}): PlanningTask {
  return { id, title: id, deadline, estimatedMinutes, priority: "Средний", status: "pending", ...overrides };
}

function webTask({ estimatedMinutes, ...rest }: PlanningTask) {
  return { ...rest, subject: null, estimated_minutes: estimatedMinutes };
}

describe("перенос расчётного ядра", () => {
  it("сохраняет оценки веб-версии, включая нормализацию и максимальное совпадение", () => {
    const titles = [
      "Прочитай главу", "Сделать ДЗ", "ЛР №3", "Контрольная", "Зачёт",
      "КОНСПЕКТ + КУРСОВАЯ", "Подготовить доклад", "Практикум", "Супертестирование", "",
    ];
    expect(titles.map(estimateTaskMinutes)).toEqual(titles.map(webEstimate));
    expect(estimateTaskMinutes("Прочитать и подготовить РЕФЕРАТ")).toBe(120);
    expect(estimateTaskMinutes("Неизвестная задача")).toBe(60);
  });

  it("после ручной правки или при редактировании оставляет длительность пользователя", () => {
    expect(estimatedTimeAfterTitleChange("Прочитать главу", "180", false, false)).toBe("45");
    expect(estimatedTimeAfterTitleChange("ЛР", "12", true, false)).toBe("12");
    expect(estimatedTimeAfterTitleChange("Зачёт", "12", false, true)).toBe("12");
  });

  it("привязывает локальную дату к дню недели без UTC-сдвига дедлайна", () => {
    expect(todayKey(new Date(2026, 9, 5, 23, 55))).toBe(today);
    expect(parseDeadline("2025-02-29")).toBeNull();
    expect(parseDeadline("2026-10-5")).toBeNull();
    expect(addCalendarDays("2024-02-28", 1)).toBe("2024-02-29");
    expect(addCalendarDays("2026-12-31", 1)).toBe("2027-01-01");
    expect(availableMinutes(today, { ...defaultPreferences, monday: 0, sunday: 720 })).toBe(0);
    expect(availableMinutes("2026-10-11", { ...defaultPreferences, sunday: 720 })).toBe(720);
  });

  it("считает семь дней по дедлайнам и сохраняет пороги нагрузки", () => {
    const tasks = [
      task("today", today, 91), task("invalid-estimate", today, NaN),
      task("done", today, 500, { status: "completed" }),
      task("last", "2026-10-11", 5), task("outside", "2026-10-12", 500),
    ];
    const availability = { ...defaultPreferences, sunday: 0 };
    const workload = analyzeWorkload(tasks, today, availability);
    expect(workload).toEqual(webWorkload(tasks.map(webTask), today, availability));
    expect(workload).toHaveLength(7);
    expect(workload[0]).toEqual({ date: today, taskCount: 2, totalMinutes: 91, level: "medium" });
    expect(workload[6]).toEqual({ date: "2026-10-11", taskCount: 1, totalMinutes: 5, level: "high" });
    expect([0, 90, 91, 180, 181].map((minutes) => getWorkloadLevel(minutes, 180)))
      .toEqual(["low", "low", "medium", "medium", "high"]);
  });

  it("распределяет работу по дедлайну, приоритету и ID, сохраняя дневные остатки", () => {
    const tuesday = "2026-10-06";
    const tasks = Object.freeze([
      Object.freeze(task("b", tuesday, 70)),
      Object.freeze(task("a", tuesday, 40)),
      Object.freeze(task("high", tuesday, 200, { priority: "Высокий" })),
      Object.freeze(task("later", "2026-10-07", 100, { priority: "Высокий" })),
    ]);
    const result = buildStudyPlan(tasks, today);
    expect(result).toEqual(webStudyPlan(tasks.map(webTask), today));
    expect(result.days.map((day) => [day.date, day.tasks.map((item) => [item.taskId, item.minutes])])).toEqual([
      [today, [["high", 180]]],
      [tuesday, [["high", 20], ["a", 40], ["b", 70], ["later", 50]]],
      ["2026-10-07", [["later", 50]]],
    ]);
    expect(result.issues).toEqual([]);
  });

  it("отличает просрочку, некорректный дедлайн и нехватку времени", () => {
    const daysOff = { ...defaultPreferences, monday: 0 };
    const tasks = [
      task("overdue", "2026-10-04", 20), task("invalid", "2026-02-30", 0),
      task("blocked", today, 70), task("done", today, 80, { status: "completed" }),
      task("partial", "2026-10-06", 200, { status: "in_progress" }),
    ];
    expect(buildStudyPlan(tasks, today, daysOff)).toEqual(webStudyPlan(tasks.map(webTask), today, daysOff));
    expect(buildStudyPlan(tasks, today, daysOff).issues.map(({ taskId, reason, unallocatedMinutes }) => [taskId, reason, unallocatedMinutes]))
      .toEqual([
        ["invalid", "invalid_deadline", 60],
        ["overdue", "overdue", 20],
        ["blocked", "insufficient_time", 70],
        ["partial", "insufficient_time", 20],
      ]);
  });

  it("закрытая неделя возвращает остаток даже для предельного дедлайна", () => {
    const off = { monday: 0, tuesday: 0, wednesday: 0, thursday: 0, friday: 0, saturday: 0, sunday: 0 };
    expect(buildStudyPlan([task("late", "9999-12-31", 700)], today, off)).toEqual({
      days: [], issues: [{ taskId: "late", title: "late", reason: "insufficient_time", unallocatedMinutes: 700 }],
    });
    expect(buildStudyPlan([task("bound", "9999-12-31", 181)], "9999-12-31").issues[0]?.unallocatedMinutes).toBe(1);
  });

  it("показывает дневной план, лимит и остаток, включая дни без занятий", () => {
    const start = "2026-12-31";
    const prefs = { ...defaultPreferences, thursday: 120, friday: 0, saturday: 90 };
    const tasks = [task("course", "2027-01-02", 180), task("inactive", "2027-01-03", 360, { status: "completed" })];
    const plan = createCalendarPlan(tasks, start, prefs);
    const web = webCalendarPlan(tasks.map(webTask), start, prefs);
    for (const date of ["2026-12-30", start, "2027-01-01", "2027-01-02", "2027-01-03"]) {
      expect(plan.day(date)).toEqual(web.day(date));
    }
    expect(plan.day("2027-01-02")?.freeMinutes).toBe(30);
  });
});

describe("границы автоматического расчёта", () => {
  const minutePerDay = { monday: 1, tuesday: 1, wednesday: 1, thursday: 1, friday: 1, saturday: 1, sunday: 1 };
  const lastDay = "2027-10-05";

  it("ограничивает обход для максимальной длительности и возвращает весь остаток", () => {
    const shiftDate = calendar.addCalendarDays;
    let shifts = 0;
    const spy = vi.spyOn(calendar, "addCalendarDays").mockImplementation((date, offset) => {
      if (++shifts >= planningHorizonDays) throw new Error("Планировщик вышел за пределы лимита переходов.");
      return shiftDate(date, offset);
    });
    try {
      const minutes = 2_147_483_647;
      const result = buildStudyPlan([task("extreme", "9999-12-31", minutes)], today, minutePerDay);

      expect(planningHorizonDays).toBe(366);
      expect(spy).toHaveBeenCalledTimes(365);
      expect(result.days).toHaveLength(366);
      expect(result.days[365]?.date).toBe(lastDay);
      const allocated = result.days.reduce((total, { tasks }) => total + tasks[0].minutes, 0);
      expect(allocated).toBe(366);
      expect(result.issues).toEqual([{
        taskId: "extreme", title: "extreme", reason: "horizon_exceeded", unallocatedMinutes: 2_147_483_281,
      }]);
      expect(allocated + result.issues[0].unallocatedMinutes).toBe(minutes);
    } finally {
      spy.mockRestore();
    }
  });

  it("различает дедлайн в последний день горизонта и дедлайн после него", () => {
    const result = buildStudyPlan([
      task("in-range", lastDay, 367),
      task("beyond", "2027-10-06", 12),
    ], today, minutePerDay);
    expect(result.issues.map(({ taskId, reason, unallocatedMinutes }) => [taskId, reason, unallocatedMinutes]))
      .toEqual([
        ["in-range", "insufficient_time", 1],
        ["beyond", "horizon_exceeded", 12],
      ]);
  });

  it("полностью распределяет далёкую задачу, если минут хватает внутри горизонта", () => {
    const result = buildStudyPlan([task("small", "9999-12-31", 1)], today, minutePerDay);
    expect(result.days).toEqual([{ date: today, tasks: [{ taskId: "small", title: "small", minutes: 1 }] }]);
    expect(result.issues).toEqual([]);
  });

  it("ограничивает календарную проекцию и не показывает неподсчитанные дни как свободные", () => {
    const plan = createCalendarPlan([task("long", "2027-10-06", 367)], today, minutePerDay);
    expect(plan.horizonEnd).toBe(lastDay);
    expect(plan.day(lastDay)?.totalMinutes).toBe(1);
    expect(plan.day("2027-10-06")).toBeNull();
    expect(plan.issues[0]).toMatchObject({ reason: "horizon_exceeded", unallocatedMinutes: 1 });
  });

  it("завершает горизонт и недельную нагрузку на 31 декабря 9999 года", () => {
    const start = "9999-12-30";
    const end = "9999-12-31";
    const tasks = [task("last", end, 400)];
    expect(calendarWindowEnd(start, 366)).toBe(end);
    expect(addCalendarDays(start, 1)).toBe(end);
    expect(addCalendarDays(end, 0)).toBe(end);
    expect(addCalendarDays("0000-01-02", -1)).toBe("0000-01-01");
    expect(() => addCalendarDays(end, 1)).toThrow(RangeError);
    expect(() => addCalendarDays("0000-01-01", -1)).toThrow(RangeError);
    expect(parseDeadline("10000-01-01")).toBeNull();

    expect(analyzeWorkload(tasks, start).map(({ date }) => date)).toEqual([start, end]);
    expect(analyzeWorkload(tasks, end)).toEqual([
      { date: end, taskCount: 1, totalMinutes: 400, level: "high" },
    ]);
    const result = createCalendarPlan(tasks, start, defaultPreferences);
    expect(result.horizonEnd).toBe(end);
    expect(result.day(start)?.totalMinutes).toBe(180);
    expect(result.day(end)?.totalMinutes).toBe(180);
    expect(result.day("10000-01-01")).toBeNull();
    expect(result.issues[0]).toMatchObject({ reason: "insufficient_time", unallocatedMinutes: 40 });
  });
});
