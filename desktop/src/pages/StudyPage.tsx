import { NotificationSettingsForm } from "../components/notifications/NotificationSettingsForm";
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

export function StudyPage({ study, reload, revision, onProfileChange, onNotificationSaved }: {
  study: StudyPreferencesController;
  reload: () => void;
  revision: number;
  onProfileChange: (revision: number) => void;
  onNotificationSaved: () => void;
}) {
  return (
    <section className="page study-page" aria-labelledby="study-title">
      <h1 id="study-title">Настройки</h1>
      {study.readError && <StudyError message={study.readError} retry={reload} />}
      {!study.preferences && !study.readError && <p role="status">Загрузка недельной доступности…</p>}
      {study.preferences && <StudyPreferencesForm
        preferences={study.preferences} saving={study.saving || study.loading} onSave={study.save} />}
      <NotificationSettingsForm revision={revision} onProfileChange={onProfileChange} onSaved={onNotificationSaved} />
    </section>
  );
}
