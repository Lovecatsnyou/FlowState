import { useEffect, useRef, useState } from "react";
import type { DatabaseConnection } from "../DatabaseIndicator";
import { PlanningPage } from "../planning/PlanningPage";
import { PlanningPreview } from "../planning/PlanningPreview";
import { useNotificationModel } from "../../hooks/useNotificationModel";
import { useLocalDate } from "../../hooks/useLocalDate";
import { usePlanning } from "../../hooks/usePlanning";
import { DashboardPage } from "../../pages/DashboardPage";
import { CalendarPage } from "../../pages/CalendarPage";
import { useStudyPreferences } from "../../hooks/useStudyPreferences";
import { useSync } from "../../hooks/useSync";
import { useAuth } from "../../hooks/useAuth";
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
  const [notificationVersion, setNotificationVersion] = useState(0);
  const ready = !auth.switching && !auth.loading && !auth.profileOutdated;
  const sync = useSync(auth.profileRevision, auth.reportProfileChange, section === "account", ready);
  useNotificationModel(auth.profileRevision, today, ready, notificationVersion,
    sync.status?.dataRevision, auth.reportProfileChange);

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
        {section === "about" && <HomePage />}
        {section === "account" && <AccountPage auth={auth} sync={ready ? sync : undefined} />}
        {!ready && section !== "account" && section !== "about" && <section className="page">
          <h1>{sectionLabels[section]}</h1>
          <p role="status">Загрузка локального профиля…</p>
        </section>}
        {ready && section !== "about" && <ProfileWorkspace
          key={auth.profileRevision} revision={auth.profileRevision} cloudRevision={sync.status?.dataRevision}
          today={today} section={section} navigate={setSection} onProfileChange={auth.reportProfileChange}
          onNotificationSaved={() => setNotificationVersion((version) => version + 1)} />}
      </main>
    </div>
  );
}

function ProfileWorkspace({ revision, today, section, navigate, onProfileChange, cloudRevision, onNotificationSaved }: {
  revision: number;
  cloudRevision: number | undefined;
  today: ReturnType<typeof useLocalDate>;
  section: Section;
  navigate: (section: Section) => void;
  onProfileChange: (revision: number) => void;
  onNotificationSaved: () => void;
}) {
  const tasks = useTasks(revision, onProfileChange);
  const study = useStudyPreferences(revision, onProfileChange);
  const planning = usePlanning(tasks, study, today);
  const applied = useRef(0);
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
    {section === "home" && <PlanningPage title="Главная" data={planning}>
      {(view) => <DashboardPage view={view} navigate={navigate} />}
    </PlanningPage>}
    {section === "tasks" && <TasksPage controller={tasks} />}
    {section === "settings" && <StudyPage study={study} reload={planning.reload} revision={revision}
      onProfileChange={onProfileChange} onNotificationSaved={onNotificationSaved} />}
    {section === "planner" && <PlanningPage title="Планировщик" data={planning}>
      {(view) => <PlanningPreview view={view} />}
    </PlanningPage>}
    {section === "calendar" && <PlanningPage title="Календарь" data={planning}>
      {(view) => <CalendarPage view={view} />}
    </PlanningPage>}
  </>;
}
