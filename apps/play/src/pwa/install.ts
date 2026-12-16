import { mobilePlatform, registerWebApp, standalone } from "./runtime";

import { listenForInstall, readOffer, requestInstall, watchOffer } from "./install-offer";

function install() {
  // Some Home Screen launchers reopen the page used to install the app.
  if (standalone()) {
    location.replace("/");
    return;
  }
  const button = document.querySelector("button")!;
  const instructions = document.getElementById("instructions")!;
  const status = document.getElementById("status")!;
  const open = document.querySelector("a")!;
  const device = mobilePlatform() ?? new URLSearchParams(location.search).get("device");
  const phone = device === "iphone" || device === "android";
  document.getElementById("iphone")!.hidden = device !== "iphone";
  document.getElementById("android")!.hidden = device !== "android";
  instructions.hidden = !phone;
  if (!phone) status.textContent = "Open this page on your iPhone or Android to install Spellwake.";

  watchOffer(() => {
    const offer = readOffer();
    instructions.hidden = !phone || offer !== "manual";
    button.hidden = offer !== "ready" && offer !== "pending";
    button.disabled = offer === "pending";
    if (offer === "installed") {
      document.querySelector("h1")!.textContent = "Spellwake";
      status.textContent = "Open Spellwake from your Home Screen.";
    }
  });
  listenForInstall();
  button.addEventListener("click", async () => {
    await requestInstall();
    open.focus({ preventScroll: true });
  });
  registerWebApp();
}

install();
