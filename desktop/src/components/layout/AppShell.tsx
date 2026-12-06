import { useEffect, useState } from "react";
import type { DatabaseConnection } from "../DatabaseIndicator";
import { PlanningPage } from "../planning/PlanningPage";
import { PlanningPreview } from "../planning/PlanningPreview";
import { useLocalDate } from "../../hooks/useLocalDate";
import { usePlanning } from "../../hooks/usePlanning";
import { DashboardPage } from "../../pages/DashboardPage";
import { Icon } from "../Icon";
import { useStudyPreferences } from "../../hooks/useStudyPreferences";
import { useTasks } from "../../hooks/useTasks";
import { TasksPage } from "../../pages/TasksPage";
import { StudyPage } from "../../pages/StudyPage";
import { HomePage } from "../../pages/HomePage";
import { getDatabaseStatus } from "../../services/database-status";
import { sectionLabels, Sidebar, type Section } from "./Sidebar";

export function AppShell() {
  const tasks = useTasks();
  const [section, setSection] = useState<Section>("home");
  const study = useStudyPreferences();
  const today = useLocalDate();
  const planning = usePlanning(tasks, study, today);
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
        {section === "home" && <PlanningPage title="Главная" data={planning}>
          {(view) => <DashboardPage view={view} navigate={setSection} />}
        </PlanningPage>}
        {section === "about" && <HomePage />}
        {section === "tasks" && <TasksPage controller={tasks} />}
        {section === "settings" && <StudyPage study={study} reload={planning.reload} />}
        {section === "planner" && <PlanningPage title="Планировщик" data={planning}>
          {(view) => <PlanningPreview view={view} />}
        </PlanningPage>}
        {section === "calendar" && (
          <section className="page">
            <h1>{sectionLabels.calendar}</h1>
            <div className="section-notice"><Icon name="info" /> Раздел в разработке</div>
          </section>
        )}
      </main>
    </div>
  );
}
