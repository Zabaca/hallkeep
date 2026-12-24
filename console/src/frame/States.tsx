import type { ReactNode } from "react";
import { Button, buttonClass } from "../kit/Button.tsx";
import { words } from "./States.words.ts";
import "./States.css";

export const DeadEnd = ({ title, children }: { title: string; children: ReactNode }) => (
  <div className="leaves alone">
    <div className="leaf dead-end">
      <h1>{title}</h1>
      {children}
    </div>
  </div>
);

const Way = ({ to, label }: { to: string; label: string }) => (
  <a className={buttonClass()} href={to}>
    {label}
  </a>
);

export const NotFound = ({ home }: { home: string }) => (
  <DeadEnd title={words.notFound.title}>
    <p>{words.notFound.detail}</p>
    <Way to={home} label={words.home} />
  </DeadEnd>
);

/** Says nothing about whether the thing exists. */
export const NotAllowed = ({ organization }: { organization: string }) => (
  <DeadEnd title={words.notAllowed.title}>
    <p>{words.notAllowed.detail(organization)}</p>
    <Way to="/apps" label={words.notAllowed.apps} />
  </DeadEnd>
);

export const Offline = ({ onRetry }: { onRetry: () => void }) => (
  <DeadEnd title={words.offline.title}>
    <p>{words.offline.detail}</p>
    <Button onClick={onRetry}>{words.offline.retry}</Button>
  </DeadEnd>
);
