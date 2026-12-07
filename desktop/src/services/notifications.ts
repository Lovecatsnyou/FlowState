import { invoke } from "@tauri-apps/api/core";
import type { Task } from "../domain/task";
import type { StudyPreferences } from "../domain/planning/study-preferences";

export interface NotificationSettings {
  enabled: boolean;
  deadlines: boolean;
  leadDays: 0 | 1 | 3 | 7;
  overdue: boolean;
  dailyPlan: boolean;
  dailyTime: string;
  workload: boolean;
  showTitles: boolean;
}

export type NotificationStatus = "available" | "system_managed" | "denied" | "unavailable";

export interface NotificationKey {
  day: string;
  profileRevision: number;
  inputsRevision: number;
}

export interface NotificationInputs {
  key: NotificationKey;
  tasks: Task[];
  preferences: StudyPreferences;
}

export interface NotificationModel {
  key: NotificationKey;
  plan: { sessions: number; minutes: number; hasUnallocated: boolean };
  workload: { taskCount: number; minutes: number; available: number } | null;
}

export function getNotificationSettings(profileRevision: number): Promise<NotificationSettings> {
  return invoke("get_notification_settings", { profileRevision });
}

export function saveNotificationSettings(profileRevision: number, input: NotificationSettings): Promise<NotificationSettings> {
  return invoke("save_notification_settings", { profileRevision, input });
}

export function getNotificationStatus(profileRevision: number): Promise<NotificationStatus> {
  return invoke("get_notification_status", { profileRevision });
}

export function sendTestNotification(profileRevision: number): Promise<void> {
  return invoke("send_test_notification", { profileRevision });
}

export function getNotificationInputs(profileRevision: number, known: NotificationKey | null): Promise<NotificationInputs | null> {
  return invoke("get_notification_inputs", { profileRevision, known });
}

export function updateNotificationModel(model: NotificationModel): Promise<void> {
  return invoke("update_notification_model", { model });
}

export function describeNotificationError(error: unknown): string {
  switch (error) {
    case "profile_changed": return "Активный профиль изменился.";
    case "invalid_settings": return "Проверьте время и период напоминания.";
    case "busy": return "Подождите несколько секунд перед следующим тестом.";
    case "unavailable": return "Система уведомлений недоступна. Проверьте разрешения и службу уведомлений ОС.";
    default: return "Не удалось загрузить или сохранить настройки уведомлений.";
  }
}
