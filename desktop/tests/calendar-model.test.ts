import { describe, expect, it } from "vitest";
import { getCalendarDays, monthForDate, shiftMonth } from "../src/domain/planning/task-calendar";

describe("месячная календарная сетка", () => {
  it("начинает неделю в понедельник и включает високосный день", () => {
    const cells = getCalendarDays({ year: 2024, month: 1 });
    expect(cells).toHaveLength(35);
    expect(cells[0]).toEqual({ key: "2024-01-29", number: 29, inMonth: false });
    expect(cells[3]).toEqual({ key: "2024-02-01", number: 1, inMonth: true });
    expect(cells[31]?.key).toBe("2024-02-29");
    expect(cells[34]?.key).toBe("2024-03-03");
  });

  it("сохраняет календарные даты при переходе через Новый год", () => {
    const december = monthForDate("2026-12-31");
    const cells = getCalendarDays(december);
    expect(cells[0]?.key).toBe("2026-11-30");
    expect(cells[cells.length - 1]?.key).toBe("2027-01-03");
    expect(shiftMonth(december, 1)).toEqual({ year: 2027, month: 0 });
    expect(shiftMonth({ year: 2027, month: 0 }, -1)).toEqual(december);
  });

  it("оставляет пустые ячейки за границами поддерживаемых годов", () => {
    const first = monthForDate("0000-01-01");
    const last = monthForDate("9999-12-31");
    expect(shiftMonth(first, -1)).toBeNull();
    expect(shiftMonth(last, 1)).toBeNull();
    const firstCells = getCalendarDays(first);
    const lastCells = getCalendarDays(last);
    expect(firstCells[0]).toBeNull();
    expect(firstCells.find(Boolean)?.key).toBe("0000-01-01");
    expect(lastCells[lastCells.length - 1]).toBeNull();
    expect(lastCells.filter(Boolean).pop()?.key).toBe("9999-12-31");
  });
});
