const shapes = {
  // The five kinds of thing: a shape is always the same kind, and never without its name.
  person: <circle cx="8" cy="8" r="7" />,
  group: (
    <>
      <circle cx="8" cy="4" r="3.7" />
      <circle cx="4" cy="11.6" r="3.7" />
      <circle cx="12" cy="11.6" r="3.7" />
    </>
  ),
  app: <rect x="1.5" y="1.5" width="13" height="13" rx="3" />,
  agent: <path d="M8 0l8 8-8 8-8-8z" />,
  file: <path d="M2 0h8l4 4v12H2z" />,

  ok: <path d="M2 8.5l4 4L14 3.5" fill="none" stroke="currentColor" strokeWidth="2.6" />,
  bad: <path d="M3 3l10 10M13 3L3 13" fill="none" stroke="currentColor" strokeWidth="2.6" />,
  not: <path d="M3 8h10" fill="none" stroke="currentColor" strokeWidth="2.6" />,
  running: (
    <circle
      cx="8"
      cy="8"
      r="5.5"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.6"
      strokeDasharray="24 11"
    />
  ),
  back: <path d="M15 8H4M8 3L3 8l5 5" fill="none" stroke="currentColor" strokeWidth="2.4" />,
  find: (
    <>
      <circle cx="6.8" cy="6.8" r="4.8" fill="none" stroke="currentColor" strokeWidth="2" />
      <path d="M10.4 10.4l4 4" stroke="currentColor" strokeWidth="2" />
    </>
  ),
  job: <path d="M1 8h11M8 3l5 5-5 5" fill="none" stroke="currentColor" strokeWidth="2.4" />,
} as const;

export type IconName = keyof typeof shapes;

export const Icon = ({ name, className }: { name: IconName; className?: string | undefined }) => (
  <svg
    className={className === undefined ? "icon" : `icon ${className}`}
    viewBox="0 0 16 16"
    fill="currentColor"
    aria-hidden="true"
    focusable="false"
  >
    {shapes[name]}
  </svg>
);
