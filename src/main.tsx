import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { LauncherView } from "./views/Launcher";
import { CrashBoundary } from "./components/CrashBoundary";
import "./styles.css";

const root = document.getElementById("root");
if (!root) throw new Error("#root missing");

createRoot(root).render(
  <StrictMode>
    <CrashBoundary>
      {new URLSearchParams(location.search).get("window") === "launcher" ? (
        <LauncherView />
      ) : (
        <App />
      )}
    </CrashBoundary>
  </StrictMode>,
);
