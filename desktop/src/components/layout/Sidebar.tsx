import { Fragment } from "react";
import { DatabaseIndicator, type DatabaseConnection } from "../DatabaseIndicator";
import { Icon, type IconName } from "../Icon";

export type Section = "home" | "tasks" | "calendar" | "planner" | "settings" | "about";

export const sectionLabels: Record<Section, string> = {
  home: "Главная",
  tasks: "Задачи",
  calendar: "Календарь",
  planner: "Планировщик",
  settings: "Настройки",
  about: "О приложении",
};

const navigation: readonly { section: Section; icon: IconName }[] = [
  { section: "home", icon: "home" },
  { section: "tasks", icon: "tasks" },
  { section: "planner", icon: "planner" },
  { section: "settings", icon: "settings" },
  { section: "calendar", icon: "calendar" },
  { section: "about", icon: "info" },
];

export function Sidebar({ section, database, onNavigate }: {
  section: Section;
  database: DatabaseConnection;
  onNavigate: (section: Section) => void;
}) {
  return (
    <aside className="sidebar">
      <div className="brand">
        <span className="brand__mark"><Icon name="brand" /></span>
        <span className="brand__name">FlowState</span>
      </div>
      <nav className="sidebar__nav" aria-label="Основная навигация">
        {navigation.map(({ section: item, icon }) => {
          const label = sectionLabels[item];
          const pending = item === "calendar";
          return (
            <Fragment key={item}>
              {pending && <span className="sidebar__group">В разработке</span>}
              <button type="button" className="nav-item"
                aria-current={section === item ? "page" : undefined}
                aria-label={pending ? label + " — в разработке" : label}
                title={pending ? label + " — в разработке" : label}
                onClick={() => onNavigate(item)}>
                <Icon name={icon} />
                <span className="nav-item__label">{label}</span>
              </button>
            </Fragment>
          );
        })}
      </nav>
      <div className="sidebar__local" aria-label="Локальный режим">
        <span className="sidebar__mode">Локальный режим</span>
        <DatabaseIndicator connection={database} />
      </div>
    </aside>
  );
}
