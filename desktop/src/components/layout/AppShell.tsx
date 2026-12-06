import { useEffect, useRef, useState } from "react";
import type { DatabaseConnection } from "../DatabaseIndicator";
import { PlanningPage } from "../planning/PlanningPage";
import { PlanningPreview } from "../planning/PlanningPreview";
import { useLocalDate } from "../../hooks/useLocalDate";
import { usePlanning } from "../../hooks/usePlanning";
import { DashboardPage } from "../../pages/DashboardPage";
import { CalendarPage } from "../../pages/CalendarPage";
import { useStudyPreferences } from "../../hooks/useStudyPreferences";
import { useSync } from "../../hooks/useSync";
import { useAuth, type AuthController } from "../../hooks/useAuth";
import { AccountPage } from "../../pages/AccountPage";
import { useTasks } from "../../hooks/useTasks";
import { TasksPage } from "../../pages/TasksPage";
import { StudyPage } from "../../pages/StudyPage";
import { HomePage } from "../../pages/HomePage";
import { getDatabaseStatus } from "../../services/database-status";
import { Sidebar, sectionLabels, type Section } from "./Sidebar";

export function AppShell() {
  const [section, setSection] = useState<Section>("home");
  const auth = useAuth();
  const today = useLocalDate();
  const [database, setDatabase] = useState<DatabaseConnection>("loading");

  useEffect(() => {
    let active = true;
    void getDatabaseStatus().then(
      (status) => { if (active) setDatabase(status); },
      () => { if (active) setDatabase("ipc_error"); },
    );
    return () => { active = false; };
  }, []);

  return (
    <div className="app-shell">
      <Sidebar section={section} database={database} onNavigate={setSection} />
      <main className="workspace">
        {section === "about" ? <HomePage />
          : auth.switching || auth.loading || auth.profileOutdated
          ? section === "account" ? <AccountPage auth={auth} /> : <section className="page">
            <h1>{sectionLabels[section]}</h1>
            <p role="status">Загрузка локального профиля…</p>
          </section>
          : <ProfileWorkspace key={auth.profileRevision} revision={auth.profileRevision}
            today={today} section={section} navigate={setSection} auth={auth} />}
      </main>
    </div>
  );
}

function ProfileWorkspace({ revision, today, section, navigate, auth }: {
  revision: number;
  today: ReturnType<typeof useLocalDate>;
  section: Section;
  navigate: (section: Section) => void;
  auth: AuthController;
}) {
  const tasks = useTasks(revision, auth.reportProfileChange);
  const study = useStudyPreferences(revision, auth.reportProfileChange);
  const planning = usePlanning(tasks, study, today);
  const sync = useSync(revision, auth.reportProfileChange, section === "account");
  const applied = useRef(0);
  const cloudRevision = sync.status?.dataRevision;
  const localBusy = tasks.loading || tasks.saving || study.loading || study.saving;
  const reloadTasks = tasks.reload;
  const reloadStudy = study.reload;

  useEffect(() => {
    if (localBusy || cloudRevision === undefined || cloudRevision <= applied.current) return;
    applied.current = cloudRevision;
    void reloadTasks();
    void reloadStudy();
  }, [cloudRevision, localBusy, reloadTasks, reloadStudy]);

  return <>
    {section === "account" && <AccountPage auth={auth} sync={sync} />}
    {section === "home" && <PlanningPage title="Главная" data={planning}>
      {(view) => <DashboardPage view={view} navigate={navigate} />}
    </PlanningPage>}
    {section === "tasks" && <TasksPage controller={tasks} />}
    {section === "settings" && <StudyPage study={study} reload={planning.reload} />}
    {section === "planner" && <PlanningPage title="Планировщик" data={planning}>
      {(view) => <PlanningPreview view={view} />}
    </PlanningPage>}
    {section === "calendar" && <PlanningPage title="Календарь" data={planning}>
      {(view) => <CalendarPage view={view} />}
    </PlanningPage>}
  </>;
}
