import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { LauncherView } from "./views/Launcher";
import { CrashBoundary } from "./components/CrashBoundary";
import "./styles.css";

const root = document.getElementById("root");
if (!root) throw new Error("#root missing");
const surface = new URLSearchParams(location.search).get("window");

createRoot(root).render(
  <StrictMode>
    <CrashBoundary>
      {surface === "launcher" || surface === "tray" ? (
        <LauncherView presentation={surface === "tray" ? "tray" : "launcher"} />
      ) : (
        <App />
      )}
    </CrashBoundary>
  </StrictMode>,
);
