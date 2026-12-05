import { PlanningPreview } from "../components/planning/PlanningPreview";
import { StudyPreferencesForm } from "../components/planning/StudyPreferencesForm";
import type { StudyPreferencesController } from "../hooks/useStudyPreferences";
import type { TasksController } from "../hooks/useTasks";

function StudyError({ message, retry }: { message: string; retry: () => void }) {
  return (
    <div className="task-panel task-message" role="alert">
      <p>{message}</p>
      <button className="button" type="button" onClick={retry}>Повторить загрузку</button>
    </div>
  );
}

export function StudyPage({ section, study, tasks }: {
  section: "planner" | "settings";
  study: StudyPreferencesController;
  tasks: TasksController;
}) {
  let content;
  if (study.readError) {
    content = <StudyError message={study.readError} retry={() => void study.reload()} />;
  } else if (!study.preferences) {
    content = <p role="status">Загрузка недельной доступности…</p>;
  } else if (section === "settings") {
    content = <StudyPreferencesForm preferences={study.preferences} saving={study.saving} onSave={study.save} />;
  } else if (tasks.error) {
    content = <StudyError message={tasks.error} retry={() => void tasks.reload()} />;
  } else if (!tasks.tasks) {
    content = <p role="status">Загрузка задач…</p>;
  } else {
    content = <PlanningPreview tasks={tasks.tasks} preferences={study.preferences} />;
  }

  return (
    <section className="page study-page" aria-labelledby="study-title">
      <h1 id="study-title">{section === "planner" ? "Планировщик" : "Настройки"}</h1>
      {content}
    </section>
  );
}
