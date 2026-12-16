import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { installButtonPointerLight } from "@spellwake/ui";
import { startDisplayScale } from "./lib/display-scale";
import { initializeRuntime } from "./lib/runtime";
import { registerWebApp } from "./pwa/runtime";
import { listenForInstall } from "./pwa/install-offer";
import "./pwa/ui-font.css";
import { Application } from "./routes/Application";

listenForInstall();
startDisplayScale();
installButtonPointerLight();
void initializeRuntime();
registerWebApp();
const root = document.getElementById("root");
if (!root) throw new Error("Application root is missing.");
createRoot(root).render(
  <StrictMode>
    <Application />
  </StrictMode>,
);
