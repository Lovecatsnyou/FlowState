import { useCallback, useEffect, useRef, useState } from "react";
import {
  describeSyncError, syncConflicts, syncStatus,
  type SyncCommand, type SyncConflict, type SyncDecision, type SyncStatus,
} from "../services/sync";

const pollInterval = 2_000;

export function useSync(revision: number, onProfileChange: (revision: number) => void, showConflicts: boolean, active: boolean) {
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [conflicts, setConflicts] = useState<{ revision: number; rows: SyncConflict[] } | null>(null);
  const [readError, setReadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const generation = useRef(0);
  const requestId = useRef(0);
  const polling = useRef(false);
  const mutating = useRef(false);

  const request = useCallback(async (command: SyncCommand, decision?: {
    conflictId: string;
    decision: SyncDecision;
  }) => {
    const poll = command === "get_sync_status";
    if (!active || mutating.current || (poll && polling.current)) return;
    const run = generation.current;
    const id = ++requestId.current;
    const isCurrent = () => run === generation.current && id === requestId.current;
    if (poll) {
      polling.current = true;
    } else {
      mutating.current = true;
      setBusy(true);
      setActionError(null);
    }
    try {
      const current = await syncStatus(command, revision, decision);
      if (!isCurrent()) return;
      if (current.profileRevision !== revision) {
        onProfileChange(revision);
        return;
      }
      setReadError(null);
      setStatus(current);
      if (showConflicts && current.conflicts > 0) {
        const rows = await syncConflicts(revision);
        if (isCurrent()) setConflicts({ revision, rows });
      } else {
        setConflicts(null);
      }
    } catch (failure) {
      if (!isCurrent()) return;
      if (failure === "profile_changed") {
        setStatus(null);
        setConflicts(null);
        onProfileChange(revision);
      }
      if (poll) setReadError(describeSyncError(failure));
      else setActionError(describeSyncError(failure));
    } finally {
      if (run === generation.current) {
        if (poll) polling.current = false;
        else {
          mutating.current = false;
          setBusy(false);
        }
      }
    }
  }, [revision, onProfileChange, showConflicts, active]);

  useEffect(() => {
    setBusy(false);
    if (!active) return;
    function reload() { void request("get_sync_status"); }
    reload();
    const timer = window.setInterval(reload, pollInterval);
    window.addEventListener("focus", reload);
    window.addEventListener("online", reload);
    return () => {
      generation.current += 1;
      polling.current = false;
      mutating.current = false;
      window.clearInterval(timer);
      window.removeEventListener("focus", reload);
      window.removeEventListener("online", reload);
    };
  }, [active, request]);

  useEffect(() => {
    setReadError(null);
    setActionError(null);
  }, [revision]);

  return {
    status: active && status?.profileRevision === revision ? status : null,
    conflicts: active && conflicts?.revision === revision ? conflicts.rows : [],
    busy, error: actionError ?? readError, request,
  };
}

export type SyncController = ReturnType<typeof useSync>;
