import { StudyPreferencesForm } from "../components/planning/StudyPreferencesForm";
import type { StudyPreferencesController } from "../hooks/useStudyPreferences";

function StudyError({ message, retry }: { message: string; retry: () => void }) {
  return (
    <div className="task-panel task-message" role="alert">
      <p>{message}</p>
      <button className="button" type="button" onClick={retry}>Повторить загрузку</button>
    </div>
  );
}

export function StudyPage({ study, reload }: {
  study: StudyPreferencesController;
  reload: () => void;
}) {
  let content;
  if (study.readError) {
    content = <StudyError message={study.readError} retry={reload} />;
  } else if (study.loading || !study.preferences) {
    content = <p role="status">Загрузка недельной доступности…</p>;
  } else {
    content = <StudyPreferencesForm preferences={study.preferences} saving={study.saving} onSave={study.save} />;
  }

  return (
    <section className="page study-page" aria-labelledby="study-title">
      <h1 id="study-title">Настройки</h1>
      {content}
    </section>
  );
}
