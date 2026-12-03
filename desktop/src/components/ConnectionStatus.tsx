const labels = {
  loading: "Подключение к Rust…",
  connected: "Rust подключён",
  failed: "Не удалось подключиться к Rust",
};

interface ConnectionStatusProps {
  status: keyof typeof labels;
  onRetry: () => void;
}

export function ConnectionStatus({ status, onRetry }: ConnectionStatusProps) {
  return (
    <footer className="connection">
      <p className="connection__status" data-status={status} role="status">
        <span className="connection__dot" aria-hidden="true" />
        {labels[status]}
      </p>
      {status === "failed" && (
        <button type="button" onClick={onRetry}>
          Повторить
        </button>
      )}
    </footer>
  );
}
