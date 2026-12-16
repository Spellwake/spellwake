import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { InstallSteps } from "../src/pwa/InstallSteps.tsx";

export function installSteps(platform: "iphone" | "android", onApp = false) {
  return renderToStaticMarkup(createElement(InstallSteps, { platform, onApp }));
}
