import { useEffect, useState } from "react";
import { todayKey } from "../domain/planning/task-calendar";

const maxCheckDelay = 60_000;

export function useLocalDate(): string {
  const [date, setDate] = useState(todayKey);

  useEffect(() => {
    let timer: number | undefined;

    function refresh() {
      window.clearTimeout(timer);
      const now = new Date();
      setDate(todayKey(now));

      const midnight = new Date(now.getTime());
      midnight.setHours(24, 0, 0, 0);
      // Some webviews have no resume event and pause their timers during sleep.
      timer = window.setTimeout(refresh, Math.min(midnight.getTime() - now.getTime(), maxCheckDelay));
    }

    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    document.addEventListener("resume", refresh);
    refresh();

    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
      document.removeEventListener("resume", refresh);
    };
  }, []);

  return date;
}
