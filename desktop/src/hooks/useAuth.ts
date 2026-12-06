import { useCallback, useEffect, useRef, useState } from "react";
import { authRequest, describeAuthError, type AuthInput, type AuthStatus } from "../services/auth";

const refreshInterval = 60_000;
const profileCheckInterval = 2_000;

export function useAuth() {
  const [status, setStatus] = useState<AuthStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [switching, setSwitching] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [rejectedRevision, setRejectedRevision] = useState(-1);
  const pending = useRef(false);
  const lastRefresh = useRef(0);

  const request = useCallback(async (
    command: Parameters<typeof authRequest>[0], input?: AuthInput,
  ) => {
    if (pending.current) return;
    pending.current = true;
    const maySwitch = command !== "get_auth_status" && command !== "refresh_auth_session";
    if (command === "refresh_auth_session") lastRefresh.current = Date.now();
    setBusy(true);
    setSwitching(maySwitch);
    if (command !== "get_auth_status") setError(null);
    try {
      setStatus(await authRequest(command, input));
    } catch (failure) {
      setError(describeAuthError(failure));
      if (command !== "get_auth_status") {
        try {
          setStatus(await authRequest("get_auth_status"));
        } catch {
          setStatus(null);
        }
      }
    } finally {
      pending.current = false;
      setSwitching(false);
      setBusy(false);
      setLoading(false);
    }
  }, []);

  const reportProfileChange = useCallback((revision: number) => {
    setRejectedRevision((previous) => Math.max(previous, revision));
    void request("get_auth_status");
  }, [request]);

  useEffect(() => { void request("get_auth_status"); }, [request]);
  const profileRevision = status?.profileRevision ?? 0;
  const profileOutdated = profileRevision <= rejectedRevision;

  const phase = status?.phase;

  useEffect(() => {
    if (phase === "checking") {
      void request("refresh_auth_session");
    }
    function resume() {
      const renewable = phase === "authenticated" || phase === "offline_local"
        || phase === "checking" || phase === "storage_unavailable";
      if (renewable && Date.now() - lastRefresh.current >= refreshInterval) {
        void request("refresh_auth_session");
      } else {
        void request("get_auth_status");
      }
    }
    function onVisibilityChange() {
      if (document.visibilityState === "visible") resume();
    }
    window.addEventListener("online", resume);
    window.addEventListener("focus", resume);
    document.addEventListener("visibilitychange", onVisibilityChange);
    let timer: number | null = null;
    if (phase === "busy" || profileOutdated) {
      // Status IPC retries the lease and reads the active profile even while another instance owns it.
      timer = window.setInterval(() => void request("get_auth_status"), profileCheckInterval);
    } else if (phase === "authenticated") {
      timer = window.setInterval(resume, refreshInterval);
    }
    return () => {
      window.removeEventListener("online", resume);
      window.removeEventListener("focus", resume);
      document.removeEventListener("visibilitychange", onVisibilityChange);
      if (timer !== null) window.clearInterval(timer);
    };
  }, [phase, profileOutdated, request]);

  return { status, loading, switching, busy, error, request, profileRevision, profileOutdated, reportProfileChange };
}

export type AuthController = ReturnType<typeof useAuth>;
