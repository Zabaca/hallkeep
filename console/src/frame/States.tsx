import type { ReactNode } from "react";
import { Button, buttonClass } from "../kit/Button.tsx";
import { paths } from "./Frame.tsx";
import { words } from "./States.words.ts";
import "./States.css";

const DeadEnd = ({ title, children }: { title: string; children: ReactNode }) => (
  <div className="leaves alone">
    <div className="leaf dead-end">
      <h1>{title}</h1>
      {children}
    </div>
  </div>
);

const Home = () => (
  <a className={buttonClass()} href={paths.home}>
    {words.home}
  </a>
);

export const NotFound = () => (
  <DeadEnd title={words.notFound.title}>
    <p>{words.notFound.detail}</p>
    <Home />
  </DeadEnd>
);

/** Says nothing about whether the thing exists. */
export const NotAllowed = ({ organization }: { organization: string }) => (
  <DeadEnd title={words.notAllowed.title}>
    <p>{words.notAllowed.detail(organization)}</p>
    <Home />
  </DeadEnd>
);

export const Offline = ({ onRetry }: { onRetry: () => void }) => (
  <DeadEnd title={words.offline.title}>
    <p>{words.offline.detail}</p>
    <Button onClick={onRetry}>{words.offline.retry}</Button>
  </DeadEnd>
);
