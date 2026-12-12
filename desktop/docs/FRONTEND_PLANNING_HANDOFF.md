# Планирование учебной нагрузки для Desktop

Для визуализации нагрузки по дням используйте распределение, рассчитанное в TypeScript из задач SQLite и недельной доступности. Существующих IPC и моделей достаточно.

| Где | Что доступно |
| --- | --- |
| [AppShell и ProfileWorkspace](../src/components/layout/AppShell.tsx) | Активная ревизия профиля, локальная дата из useLocalDate, контроллеры задач и доступности. Результат обновляется при изменении исходных данных, смене профиля и даты. |
| [usePlanning](../src/hooks/usePlanning.ts) и [PlanningPage](../src/components/planning/PlanningPage.tsx) | Готовый PlanningView, состояния загрузки, ошибки и повторного чтения. |
| [createPlanningView и PlanningView](../src/domain/planning/view.ts) | view.today, view.preferences, view.plan. view.deadlines и view.workload описывают дедлайны. |
| [createCalendarPlan и CalendarPlanDay](../src/domain/planning/calendar-plan.ts) | plan.day(date) возвращает availableMinutes, totalMinutes, freeMinutes и массив tasks. Дата передаётся ключом. |
| [buildStudyPlan, PlanningTask, PlanItem и PlanIssue](../src/domain/planning/planner.ts) | Исходный результат days с датами и задачами, а также issues с остатком минут и причиной на задачу. PlanItem содержит taskId, title и minutes выделенной части. |

Rust-команды [list_tasks](../src-tauri/src/commands/tasks.rs) и [get_study_preferences](../src-tauri/src/commands/study_preferences.rs) читают SQLite с проверкой ревизии профиля. Клиентские адаптеры находятся в [services/tasks.ts](../src/services/tasks.ts) и [services/study-preferences.ts](../src/services/study-preferences.ts). [Rust DTO задачи](../src-tauri/src/domain/task.rs) сериализуется в camelCase. Недельная доступность — целые минуты от 0 до 720 по ключам monday–sunday. [Rust DTO доступности](../src-tauri/src/repositories/study_preferences.rs) · [TypeScript тип](../src/domain/planning/study-preferences.ts).

## Пример модели для графика

Компонент принимает готовый view от PlanningPage.

~~~ts
import type { PlanningView } from "../domain/planning/view";
import { addCalendarDays, calendarDaysBetween } from "../domain/planning/task-calendar";

export function getWeeklyRows(view: PlanningView) {
  const { today, plan } = view;
  const count = Math.min(7, calendarDaysBetween(today, plan.horizonEnd) + 1);
  return Array.from({ length: count }, (_, index) => {
    const date = addCalendarDays(today, index);
    const day = plan.day(date);
    if (!day) return { date, state: "uncomputed" as const };

    return {
      date,
      state: "planned" as const,
      plannedMinutes: day.totalMinutes,
      availableMinutes: day.availableMinutes,
      freeMinutes: day.freeMinutes,
      sessions: day.tasks,
      loadRatio: day.availableMinutes > 0 ? day.totalMinutes / day.availableMinutes : null,
    };
  });
}
~~~

- Даты передаются как локальные ключи YYYY-MM-DD. Для перебора используйте [task-calendar.ts](../src/domain/planning/task-calendar.ts). Горизонт включает сегодня, не превышает 366 дней и ограничен 31.12.9999.
- null от plan.day(date) означает день вне расчёта или некорректный ключ. Для рассчитанного дня без занятий tasks пустой и totalMinutes равен 0. При нулевой доступности укажите отсутствие учебного времени и оставьте долю неопределённой.
- Задача может иметь несколько сессий в разные дни. Для дневных подсказок берите minutes из сессии. По taskId можно подтянуть предмет, статус и дедлайн из загруженных задач профиля.
- view.workload группирует трудоёмкость по дедлайнам. Для новой шкалы распределённого времени сравнивайте totalMinutes с availableMinutes из plan.day(date).

## Нераспределённые минуты

view.plan.issues содержит остатки по задачам за весь горизонт. Для общего показателя один раз сложите unallocatedMinutes для каждого элемента. Часть минут той же задачи может присутствовать в дневных сессиях. Выполненные задачи исключены из планирования.

| reason | Что выводить |
| --- | --- |
| invalid_deadline | Некорректная дата дедлайна |
| overdue | Срок задачи уже прошёл |
| insufficient_time | Недостаточно доступного времени к дедлайну |
| horizon_exceeded | Часть нагрузки выходит за горизонт расчёта |

Примеры отображения есть в [PlanningPreview](../src/components/planning/PlanningPreview.tsx), [CalendarSessions](../src/components/calendar/CalendarSessions.tsx) и [PlanDetails](../src/components/planning/PlanDetails.tsx). Границы и точный остаток покрывают [тесты ядра](../tests/planning-engine.test.ts) и [тесты календарной модели](../tests/calendar-model.test.ts).
