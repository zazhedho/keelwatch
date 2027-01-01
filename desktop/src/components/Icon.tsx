const shapes = {
  down: <path d="M6 6l12 12M18 6L6 18" />,
  up: <path d="M5 12.5l4.5 4.5L19 7.5" />,
  paused: <path d="M9 6v12M15 6v12" />,
  wait: <><circle cx="12" cy="12" r="8" /><path d="M12 7.5V12l3 2" /></>,
  unknown: <path d="M8.5 9a3.5 3.5 0 1 1 5.2 3c-1.1.7-1.7 1.3-1.7 2.5M12 18.5v.01" />,
  overview: <path d="M4 11l8-7 8 7v9h-5v-6H9v6H4z" />,
  settings: <><path d="M4 7h9M19 7h1M4 17h1M11 17h9" /><circle cx="16" cy="7" r="2.6" /><circle cx="8" cy="17" r="2.6" /></>,
  plus: <path d="M12 5v14M5 12h14" />,
  back: <path d="M15 5l-7 7 7 7" />,
};

export function Icon({ name }: { name: keyof typeof shapes }) {
  return <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">{shapes[name]}</svg>;
}
