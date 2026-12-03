import { useEffect, useState } from "react";
import { ConnectionStatus } from "../components/ConnectionStatus";
import type { AppInfo } from "../domain/app-info";
import { getAppInfo } from "../services/app-info";

type Connection =
  | { status: "loading" }
  | { status: "connected"; info: AppInfo }
  | { status: "failed" };

const platformNames: Record<string, string> = {
  linux: "Linux",
  macos: "macOS",
  windows: "Windows",
};

export function HomePage() {
  const [connection, setConnection] = useState<Connection>({ status: "loading" });
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let active = true;

    void getAppInfo().then(
      (info) => {
        if (active) setConnection({ status: "connected", info });
      },
      (error: unknown) => {
        if (!active) return;

        console.error("get_app_info failed", error);
        setConnection({ status: "failed" });
      },
    );

    return () => {
      active = false;
    };
  }, [attempt]);

  const info = connection.status === "connected" ? connection.info : null;

  function retry() {
    setConnection({ status: "loading" });
    setAttempt((previous) => previous + 1);
  }

  return (
    <main className="home">
      <section className="app-card" aria-labelledby="app-name">
        <header className="app-card__header">
          <h1 id="app-name">{info?.name ?? "FlowState"}</h1>
          <p>Desktop Edition</p>
        </header>

        <dl className="app-info" aria-busy={connection.status === "loading"}>
          <div>
            <dt>Версия</dt>
            <dd>{info?.version ?? "—"}</dd>
          </div>
          <div>
            <dt>Операционная система</dt>
            <dd>{info ? (platformNames[info.os] ?? info.os) : "—"}</dd>
          </div>
          <div>
            <dt>Архитектура</dt>
            <dd>{info?.arch ?? "—"}</dd>
          </div>
        </dl>

        <ConnectionStatus status={connection.status} onRetry={retry} />
      </section>
    </main>
  );
}
