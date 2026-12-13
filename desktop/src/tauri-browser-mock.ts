type MockTask = {
  id: string;
  title: string;
  subject: string;
  deadline: string;
  estimatedMinutes: number;
  priority: "Низкий" | "Средний" | "Высокий";
  status: "pending" | "in_progress" | "completed";
  createdAt: string;
  updatedAt: string;
};

const nowIso = new Date().toISOString();

let mockTasks: MockTask[] = [
  {
    id: "task-1",
    title: "Курсовая по архитектуре ПО",
    subject: "Проектирование ИС",
    deadline: new Date(Date.now() + 86400000 * 2).toISOString().slice(0, 10),
    estimatedMinutes: 180,
    priority: "Высокий",
    status: "in_progress",
    createdAt: nowIso,
    updatedAt: nowIso,
  },
  {
    id: "task-2",
    title: "Лабораторная работа № 4",
    subject: "Базы данных",
    deadline: new Date(Date.now() + 86400000 * 4).toISOString().slice(0, 10),
    estimatedMinutes: 90,
    priority: "Средний",
    status: "pending",
    createdAt: nowIso,
    updatedAt: nowIso,
  },
];

let mockPreferences = {
  availableMinutesByDay: {
    monday: 120,
    tuesday: 120,
    wednesday: 90,
    thursday: 120,
    friday: 60,
    saturday: 180,
    sunday: 0,
  },
  monday: 120,
  tuesday: 120,
  wednesday: 90,
  thursday: 120,
  friday: 60,
  saturday: 180,
  sunday: 0,
};

let mockAuthStatus = {
  phase: "authenticated" as const,
  profileRevision: 1,
  localProfile: "account" as const,
  email: "student@flowstate.ru",
  needsProfileChoice: false,
  storageWarning: false,
  remoteRevoked: null as boolean | null,
};

export async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const tauriInternals = (
    window as unknown as { __TAURI_INTERNALS__?: { invoke?: typeof invoke } }
  ).__TAURI_INTERNALS__;

  if (tauriInternals?.invoke) {
    return tauriInternals.invoke<T>(cmd, args);
  }

  switch (cmd) {
    case "get_app_info":
      return {
        name: "FlowState",
        version: "1.0.0-rc.2 (Browser Preview)",
        os: "Windows",
        arch: "x86_64",
        schemaVersion: 3,
      } as T;

    case "get_database_status":
      return { connected: true, path: "browser-preview.sqlite" } as T;

    case "get_auth_status":
    case "refresh_auth_session":
      return { ...mockAuthStatus } as T;

    case "sign_out":
      mockAuthStatus = {
        ...mockAuthStatus,
        phase: "guest",
        localProfile: "guest",
        email: null,
        profileRevision: mockAuthStatus.profileRevision + 1,
        remoteRevoked: true,
      };
      return { ...mockAuthStatus } as T;

    case "sign_in":
    case "sign_up": {
      const input = (args?.input ?? {}) as { email?: string };
      mockAuthStatus = {
        ...mockAuthStatus,
        phase: "authenticated",
        localProfile: "account",
        email: input.email || "student@flowstate.ru",
        profileRevision: mockAuthStatus.profileRevision + 1,
        remoteRevoked: null,
      };
      return { ...mockAuthStatus } as T;
    }

    case "list_tasks":
      return [...mockTasks] as T;

    case "get_task":
      return (mockTasks.find((t) => t.id === args?.id) ?? mockTasks[0]) as T;

    case "create_task": {
      const input = (args?.input ?? {}) as Partial<MockTask>;
      const created: MockTask = {
        id: `task-${Date.now()}`,
        title: input.title || "Новая задача",
        subject: input.subject || "Общий предмет",
        deadline: input.deadline || new Date().toISOString().slice(0, 10),
        estimatedMinutes: Number(input.estimatedMinutes) || 60,
        priority: input.priority || "Средний",
        status: input.status || "pending",
        createdAt: new Date().toISOString(),
        updatedAt: new Date().toISOString(),
      };
      mockTasks = [created, ...mockTasks];
      return created as T;
    }

    case "update_task": {
      const id = String(args?.id ?? "");
      const input = (args?.input ?? {}) as Partial<MockTask>;
      let updatedItem = mockTasks[0];
      mockTasks = mockTasks.map((t) => {
        if (t.id !== id) return t;
        updatedItem = { ...t, ...input, updatedAt: new Date().toISOString() };
        return updatedItem;
      });
      return updatedItem as T;
    }

    case "delete_task": {
      const id = String(args?.id ?? "");
      mockTasks = mockTasks.filter((t) => t.id !== id);
      return id as T;
    }

    case "get_study_preferences":
      return { ...mockPreferences } as T;

    case "save_study_preferences":
      mockPreferences = { ...mockPreferences, ...(args?.input as typeof mockPreferences) };
      return { ...mockPreferences } as T;

    case "get_sync_status":
      return { enabled: false, state: "idle", pendingCount: 0 } as T;

    default:
      return null as T;
  }
}

export async function listen(): Promise<() => void> {
  return () => {};
}

export async function emit(): Promise<void> {}
