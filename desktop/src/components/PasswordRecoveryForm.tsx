import { useRef, useState, type FormEvent } from "react";
import { describeAuthError, requestPasswordRecovery, resetPasswordWithCode } from "../services/auth";

export function PasswordRecoveryForm({ onClose, onReset }: {
  onClose: () => void;
  onReset: () => void;
}) {
  const [email, setEmail] = useState("");
  const [codeSent, setCodeSent] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const pending = useRef(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending.current) return;
    const form = event.currentTarget;
    const data = new FormData(form);
    pending.current = true;
    setBusy(true);
    setError(null);
    try {
      if (codeSent) {
        const code = String(data.get("code") ?? "");
        const password = String(data.get("password") ?? "");
        form.reset();
        await resetPasswordWithCode(email, code, password);
        onReset();
      } else {
        await requestPasswordRecovery(email);
        setCodeSent(true);
      }
    } catch (failure) {
      setError(describeAuthError(failure));
    } finally {
      pending.current = false;
      setBusy(false);
    }
  }

  return <form className="account-form" onSubmit={(event) => void submit(event)}>
    {!codeSent ? <div className="form-field">
      <label htmlFor="recovery-email">Email аккаунта</label>
      <input id="recovery-email" type="email" autoComplete="email" required
        maxLength={254} value={email} onChange={(event) => setEmail(event.target.value)} disabled={busy} />
    </div> : <>
      <p role="status">Если для этого адреса доступно восстановление, письмо с кодом придёт на {email}.</p>
      <div className="form-field">
        <label htmlFor="recovery-code">Код из письма</label>
        <input id="recovery-code" name="code" inputMode="numeric" autoComplete="one-time-code"
          pattern="[0-9]{6,10}" required maxLength={10} disabled={busy} />
      </div>
      <div className="form-field">
        <label htmlFor="recovery-password">Новый пароль</label>
        <input id="recovery-password" name="password" type="password" autoComplete="new-password"
          required maxLength={1024} disabled={busy} />
      </div>
    </>}
    {error && <p className="inline-error" role="alert">{error}</p>}
    <div className="account-actions">
      <button type="submit" className="button button--primary" disabled={busy}>
        {codeSent ? "Сменить пароль" : "Отправить код"}
      </button>
      {codeSent && <button type="button" className="button" disabled={busy} onClick={() => {
        setCodeSent(false);
        setError(null);
      }}>Запросить новый код</button>}
      <button type="button" className="button" disabled={busy} onClick={onClose}>Ко входу</button>
    </div>
  </form>;
}
