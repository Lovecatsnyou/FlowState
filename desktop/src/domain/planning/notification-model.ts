import type { NotificationInputs, NotificationModel } from "../../services/notifications";
import { createCalendarPlan } from "./calendar-plan";
import { availableMinutes } from "./study-preferences";
import { analyzeWorkload } from "./workload";

export function createNotificationModel({ key, tasks, preferences }: NotificationInputs): NotificationModel {
  const { day } = key;
  const calendar = createCalendarPlan(tasks, day, preferences, "horizon");
  const sessions = calendar.day(day);
  const due = analyzeWorkload(tasks, day, preferences)[0];
  return {
    key,
    plan: {
      sessions: sessions?.tasks.length ?? 0,
      minutes: sessions?.totalMinutes ?? 0,
      hasUnallocated: calendar.issues.length > 0,
    },
    workload: due?.level === "high" ? {
      taskCount: due.taskCount,
      minutes: due.totalMinutes,
      available: availableMinutes(day, preferences),
    } : null,
  };
}
