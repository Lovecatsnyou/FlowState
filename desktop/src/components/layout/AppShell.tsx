import { useEffect, useState } from "react";
import type { DatabaseConnection } from "../DatabaseIndicator";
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
  const [section, setSection] = useState<Section>("tasks");
  const isStudySection = section === "planner" || section === "settings";
  const study = useStudyPreferences(isStudySection);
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
        {section === "home" ? <HomePage /> : section === "tasks" ? <TasksPage controller={tasks} />
          : isStudySection ? <StudyPage section={section} study={study} tasks={tasks} /> : (
          <section className="page">
            <h1>{sectionLabels[section]}</h1>
            <div className="section-notice"><Icon name="info" /> Раздел в разработке</div>
          </section>
        )}
      </main>
    </div>
  );
}
