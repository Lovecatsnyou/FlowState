import { useEffect, useRef } from "react";
import { parseDeadline } from "../domain/planning/task-calendar";
import { createNotificationModel } from "../domain/planning/notification-model";
import { getNotificationInputs, updateNotificationModel, type NotificationKey } from "../services/notifications";

export function useNotificationModel(
  revision: number,
  today: string,
  active: boolean,
  settingsVersion: number,
  cloudVersion: number | undefined,
  onProfileChange: (revision: number) => void,
) {
  const known = useRef<NotificationKey | null>(null);

  useEffect(() => {
    if (!active || !parseDeadline(today)) return;
    let alive = true;
    let loading = false;

    async function refresh() {
      if (loading) return;
      loading = true;
      try {
        const previous = known.current;
        const inputs = await getNotificationInputs(revision,
          previous?.profileRevision === revision && previous.day === today ? previous : null);
        if (!alive || !inputs || inputs.key.day !== today || inputs.key.profileRevision !== revision) return;
        await updateNotificationModel(createNotificationModel(inputs));
        if (alive) known.current = inputs.key;
      } catch (error) {
        if (alive && error === "profile_changed") onProfileChange(revision);
      } finally {
        loading = false;
      }
    }

    function onReturn() { void refresh(); }

    onReturn();
    const timer = window.setInterval(onReturn, 15_000);
    window.addEventListener("focus", onReturn);
    document.addEventListener("visibilitychange", onReturn);
    document.addEventListener("resume", onReturn);
    return () => {
      alive = false;
      window.clearInterval(timer);
      window.removeEventListener("focus", onReturn);
      document.removeEventListener("visibilitychange", onReturn);
      document.removeEventListener("resume", onReturn);
    };
  }, [revision, today, active, settingsVersion, cloudVersion, onProfileChange]);
}
