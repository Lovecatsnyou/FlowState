import { useCallback, useEffect, useRef, useState } from "react";
import { authRequest, describeAuthError, type AuthInput, type AuthStatus } from "../services/auth";

const interval = 60_000;

export function useAuth() {
  const [status, setStatus] = useState<AuthStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [switching, setSwitching] = useState(false);
  const [error, setError] = useState<string | null>(null);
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

  useEffect(() => { void request("get_auth_status"); }, [request]);
  const phase = status?.phase;

  useEffect(() => {
    if (phase === "checking" && lastRefresh.current === 0) {
      void request("refresh_auth_session");
    }
    function resume() {
      const renewable = phase === "authenticated" || phase === "offline_local"
        || phase === "checking" || phase === "storage_unavailable";
      if (renewable && Date.now() - lastRefresh.current >= interval) {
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
    const timer = phase === "authenticated" ? window.setInterval(resume, interval) : null;
    return () => {
      window.removeEventListener("online", resume);
      window.removeEventListener("focus", resume);
      document.removeEventListener("visibilitychange", onVisibilityChange);
      if (timer !== null) window.clearInterval(timer);
    };
  }, [phase, request]);

  return { status, loading, switching, busy, error, request };
}

export type AuthController = ReturnType<typeof useAuth>;
