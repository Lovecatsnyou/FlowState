import { DatabaseIndicator, type DatabaseConnection } from "../DatabaseIndicator";
import { Icon, type IconName } from "../Icon";

export type Section = "home" | "tasks" | "calendar" | "planner" | "settings" | "account" | "about";

export const sectionLabels: Record<Section, string> = {
  home: "Главная",
  tasks: "Задачи",
  calendar: "Календарь",
  planner: "Планировщик",
  settings: "Настройки",
  account: "Аккаунт",
  about: "О приложении",
};

const navigation: readonly { section: Section; icon: IconName }[] = [
  { section: "home", icon: "home" },
  { section: "tasks", icon: "tasks" },
  { section: "calendar", icon: "calendar" },
  { section: "planner", icon: "planner" },
  { section: "settings", icon: "settings" },
  { section: "account", icon: "account" },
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
          return (
            <button key={item} type="button" className="nav-item"
              aria-current={section === item ? "page" : undefined}
              aria-label={label} title={label} onClick={() => onNavigate(item)}>
              <Icon name={icon} />
              <span className="nav-item__label">{label}</span>
            </button>
          );
        })}
      </nav>
      <div className="sidebar__local" aria-label="Локальные данные">
        <span className="sidebar__mode">Локальные данные</span>
        <DatabaseIndicator connection={database} />
      </div>
    </aside>
  );
}
