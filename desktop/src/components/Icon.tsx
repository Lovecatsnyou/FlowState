const paths = {
  brand: "M3 13h4l3-7 4 12 3-5h4",
  home: "m3 10 9-7 9 7v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-9Zm7 10v-6h4v6",
  tasks: "M8 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-3M8 4h8v4H8zM7 14l3 3 6-6",
  calendar: "M4 5h16a1 1 0 0 1 1 1v14H3V6a1 1 0 0 1 1-1Zm3-2v5m10-5v5M3 10h18m-14 5h2m4 0h2",
  planner: "M4 5h3m-3 7h3m-3 7h3M11 5h9m-9 7h7m-7 7h8",
  settings: "M4 6h16M4 12h16M4 18h16M8 4v4m8 2v4m-6 2v4",
  plus: "M12 5v14M5 12h14",
  search: "M20 20l-4.1-4.1M17 11a6 6 0 1 1-12 0 6 6 0 0 1 12 0Z",
  refresh: "M20 7v5h-5m5 0a8 8 0 1 0-1.6 5",
  edit: "m14 5 5 5m-14 9 4.5-1 10-10a2.1 2.1 0 0 0-3-3l-10 10L5 19Z",
  delete: "M4 7h16M9 7V4h6v3m2 0-1 13H8L7 7m3 4v5m4-5v5",
  close: "m6 6 12 12M18 6 6 18",
  clock: "M12 7v5l3 2m6-2a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z",
  check: "m5 12 4 4L19 6",
  info: "M12 11v5m0-8h.01M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z",
  account: "M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2m12-13a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z",
  chevron: "m6 9 6 6 6-6",
} as const;

export type IconName = keyof typeof paths;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg aria-hidden="true" focusable="false" width="20" height="20" viewBox="0 0 24 24"
      fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round">
      <path d={paths[name]} />
    </svg>
  );
}
