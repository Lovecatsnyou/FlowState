import { invoke } from "@tauri-apps/api/core";

export type AuthPhase =
  | "guest" | "checking" | "authenticated" | "offline_local" | "reauthenticate"
  | "email_confirmation" | "configuration_missing" | "configuration_error"
  | "storage_unavailable" | "busy";

export interface AuthStatus {
  phase: AuthPhase;
  profileRevision: number;
  localProfile: "guest" | "account";
  email: string | null;
  needsProfileChoice: boolean;
  storageWarning: boolean;
  remoteRevoked: boolean | null;
}

type AuthCommand = "get_auth_status" | "sign_in" | "sign_up" | "sign_out" |
  "refresh_auth_session" | "link_guest_profile" | "use_account_profile";

export interface AuthInput { email: string; password: string }

export function authRequest(command: AuthCommand, input?: AuthInput): Promise<AuthStatus> {
  return input ? invoke<AuthStatus>(command, { input }) : invoke<AuthStatus>(command);
}

export function requestPasswordRecovery(email: string): Promise<void> {
  return invoke("request_password_recovery", { input: { email } });
}

export function resetPasswordWithCode(email: string, code: string, password: string): Promise<void> {
  return invoke("reset_password_with_code", { input: { email, code, password } });
}

const messages: Record<string, string> = {
  configuration: "Проверьте конфигурацию проекта авторизации.",
  invalid_input: "Проверьте email и пароль.",
  invalid_credentials: "Неверный email или пароль.",
  invalid_recovery_code: "Код неверный или истёк. Проверьте код или запросите новый.",
  email_unconfirmed: "Подтвердите адрес по ссылке из письма, затем войдите.",
  account_exists: "Такой аккаунт уже существует. Попробуйте войти.",
  rate_limited: "Слишком много запросов. Подождите и повторите попытку.",
  network: "Сервис авторизации недоступен. Локальные данные доступны.",
  protocol: "Сервис авторизации вернул неожиданный ответ.",
  invalid_session: "Сессия истекла. Войдите снова.",
  local_profile: "Не удалось открыть или переключить локальный профиль.",
  profile_conflict: "Аккаунт уже связан с локальным профилем. Откройте его отдельно.",
  busy: "Дождитесь завершения операции авторизации или закройте другое окно FlowState.",
};

export function describeAuthError(error: unknown): string {
  const code = error && typeof error === "object" && "code" in error ? error.code : null;
  return typeof code === "string" && Object.prototype.hasOwnProperty.call(messages, code)
    ? messages[code] : "Не удалось получить состояние аккаунта.";
}
