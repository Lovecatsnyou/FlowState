import { useState, type FormEvent } from "react";
import type { AuthController } from "../hooks/useAuth";
import { SyncPanel } from "../components/sync/SyncPanel";
import { PasswordRecoveryForm } from "../components/PasswordRecoveryForm";
import type { SyncController } from "../hooks/useSync";
import type { AuthPhase } from "../services/auth";

const statusLabels: Record<AuthPhase, string> = {
  guest: "Гостевой режим",
  checking: "Проверка сохранённой сессии…",
  authenticated: "Облачная сессия подтверждена.",
  offline_local: "Локальный профиль доступен. Облачная сессия сейчас не подтверждена.",
  reauthenticate: "Требуется повторный вход.",
  email_confirmation: "Подтвердите адрес по ссылке из письма, затем войдите.",
  configuration_missing: "Облачная авторизация не настроена.",
  configuration_error: "Не удалось подключить настроенный проект авторизации.",
  storage_unavailable: "Не удалось прочитать системное хранилище сессии.",
  busy: "Облачная сессия используется другим экземпляром FlowState.",
};

export function AccountPage({ auth, sync }: { auth: AuthController; sync?: SyncController }) {
  const [register, setRegister] = useState(false);
  const [recovery, setRecovery] = useState(false);
  const [passwordChanged, setPasswordChanged] = useState(false);
  const { status, busy, loading, request } = auth;
  const phase = status?.phase;
  const formAvailable = phase === "guest" || phase === "reauthenticate" || phase === "email_confirmation";
  const canRefresh = phase === "offline_local" || phase === "storage_unavailable";
  const canLeave = phase !== "busy" && (
    status?.localProfile === "account" || phase === "authenticated" || canRefresh
  );

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    setPasswordChanged(false);
    const form = event.currentTarget;
    const data = new FormData(form);
    const email = String(data.get("email") ?? "");
    const password = String(data.get("password") ?? "");
    const field = form.elements.namedItem("password");
    if (field instanceof HTMLInputElement) field.value = "";
    void request(register ? "sign_up" : "sign_in", { email, password });
  }

  return (
    <section className="page account-page" aria-labelledby="account-title">
      <header className="page-header">
        <h1 id="account-title" className="page-title">Аккаунт</h1>
      </header>
      <div className="task-panel account-panel">
        <p role="status">{phase ? statusLabels[phase] : loading ? "Загрузка состояния аккаунта…" : "Состояние аккаунта недоступно."}</p>
        <p>{status?.localProfile === "account" ? "Открыт локальный профиль аккаунта." : "Гостевой профиль работает без регистрации и интернета."}</p>
        {status?.email && <p className="account-email">{status.email}</p>}
        <p>Задачи и настройки хранятся на этом устройстве и доступны без интернета.</p>
        {auth.error && !recovery && <p className="inline-error" role="alert">{auth.error}</p>}
        {passwordChanged && <p role="status">Пароль изменён. Войдите с новым паролем.</p>}
        {status?.storageWarning && <p role="status">Системное хранилище сессии недоступно. Сессия может не восстановиться после перезапуска.</p>}
        {status?.remoteRevoked === false && <p role="status">Локальный выход выполнен. Завершить сессию на сервере не удалось.</p>}
        {status?.needsProfileChoice && <>
          <p>Выберите, какие данные открыть для аккаунта {status.email}.</p>
          <div className="account-actions">
            <button type="button" className="button button--primary" disabled={busy}
              onClick={() => void request("link_guest_profile")}>Связать текущие локальные данные с аккаунтом</button>
            <button type="button" className="button" disabled={busy}
              onClick={() => void request("use_account_profile")}>Использовать отдельный профиль</button>
          </div>
        </>}
        {formAvailable && recovery && <PasswordRecoveryForm onClose={() => setRecovery(false)} onReset={() => {
          setRecovery(false);
          setPasswordChanged(true);
        }} />}
        {formAvailable && !recovery && <form className="account-form" onSubmit={submit}>
          <div className="form-field">
            <label htmlFor="account-email">Email</label>
            <input id="account-email" name="email" type="email" autoComplete="email" required maxLength={254} disabled={busy} />
          </div>
          <div className="form-field">
            <label htmlFor="account-password">Пароль</label>
            <input key={String(register)} id="account-password" name="password" type="password"
              autoComplete={register ? "new-password" : "current-password"} required maxLength={1024} disabled={busy} />
          </div>
          <div className="account-actions">
            <button type="submit" className="button button--primary" disabled={busy}>
              {busy ? "Подождите…" : register ? "Создать аккаунт" : "Войти"}
            </button>
            <button type="button" className="button" disabled={busy} onClick={() => setRegister(!register)}>
              {register ? "Уже есть аккаунт" : "Регистрация"}
            </button>
            {!register && <button type="button" className="button" disabled={busy}
              onClick={() => { setPasswordChanged(false); setRecovery(true); }}>
              Восстановить пароль
            </button>}
          </div>
        </form>}
        <div className="account-actions">
          {canRefresh && <button className="button" type="button" disabled={busy}
            onClick={() => void request("refresh_auth_session")}>Проверить сессию</button>}
          {!status && !loading && <button className="button" type="button" disabled={busy}
            onClick={() => void request("get_auth_status")}>Повторить загрузку</button>}
          {canLeave && <button className="button" type="button" disabled={busy}
            onClick={() => void request("sign_out")}>Выйти</button>}
        </div>
      </div>
      {sync && <SyncPanel sync={sync} canEnable={phase === "authenticated" && status?.localProfile === "account"} />}
    </section>
  );
}
