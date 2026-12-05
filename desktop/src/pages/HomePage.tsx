import { useEffect, useState } from "react";
import { ConnectionStatus } from "../components/ConnectionStatus";
import { DatabaseIndicator, type DatabaseConnection } from "../components/DatabaseIndicator";
import type { AppInfo } from "../domain/app-info";
import { getAppInfo } from "../services/app-info";
import { getDatabaseStatus } from "../services/database-status";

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
  const [database, setDatabase] = useState<DatabaseConnection>("loading");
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

    void getDatabaseStatus().then(
      (status) => {
        if (active) setDatabase(status);
      },
      () => {
        if (active) setDatabase("ipc_error");
      },
    );

    return () => {
      active = false;
    };
  }, [attempt]);

  const info = connection.status === "connected" ? connection.info : null;

  const schemaVersion = typeof database === "object" ? database.schemaVersion : null;

  function retry() {
    setConnection({ status: "loading" });
    setDatabase("loading");
    setAttempt((previous) => previous + 1);
  }

  return (
    <div className="home">
      <section className="app-card" aria-labelledby="app-name">
        <header className="app-card__header">
          <h1 id="app-name">{info?.name ?? "FlowState"}</h1>
          <p>О приложении · Desktop Edition</p>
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
          <div>
            <dt>Версия схемы SQLite</dt>
            <dd>{schemaVersion ?? "—"}</dd>
          </div>
        </dl>

        <footer className="app-card__connections">
          <ConnectionStatus status={connection.status} onRetry={retry} />
          <DatabaseIndicator connection={database} />
        </footer>
      </section>
    </div>
  );
}
