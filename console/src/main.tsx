import { StrictMode } from "react";
import { I18nProvider } from "react-aria-components";
import { createRoot } from "react-dom/client";
import { App } from "./app/App.tsx";
import "./styles/base.css";

// The page of every part is in the development server only: a build leaves it out.
const Page =
  import.meta.env.DEV && window.location.pathname === "/kit"
    ? (await import("./kit-page/KitPage.tsx")).KitPage
    : App;

const root = document.getElementById("root");
if (root === null) throw new Error("index.html has no #root");
createRoot(root).render(
  <StrictMode>
    <I18nProvider locale="en-GB">
      <Page />
    </I18nProvider>
  </StrictMode>,
);
