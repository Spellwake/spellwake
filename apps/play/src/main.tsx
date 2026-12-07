import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { installButtonPointerLight } from "@spellwake/ui";
import { startDisplayScale } from "./lib/display-scale";
import { initializeRuntime } from "./lib/runtime";
import { Application } from "./routes/Application";

startDisplayScale();
installButtonPointerLight();
void initializeRuntime();
const root = document.getElementById("root");
if (!root) throw new Error("Application root is missing.");
createRoot(root).render(
  <StrictMode>
    <Application />
  </StrictMode>,
);
