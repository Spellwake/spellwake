function platform() {
  const { userAgent, maxTouchPoints } = navigator;
  // Android also reports Linux. iPadOS can request the desktop Mac site.
  if (/Android/i.test(userAgent)) return "android";
  if (/iPhone|iPad|iPod/i.test(userAgent) || (/Macintosh/i.test(userAgent) && maxTouchPoints > 1))
    return "iphone";
  if (/Macintosh|Mac OS X/i.test(userAgent)) return "mac";
  if (/Linux/i.test(userAgent)) return "linux";
  return "windows";
}

// The Mac user agent can say "Intel" on Apple silicon. Only trust an explicit chip hint.
async function macPackage() {
  const { userAgentData } = navigator as Navigator & {
    userAgentData?: {
      getHighEntropyValues(keys: string[]): Promise<{ architecture?: string }>;
    };
  };
  try {
    const hints = await userAgentData?.getHighEntropyValues(["architecture"]);
    if (hints?.architecture === "arm") return "macArm64";
    if (hints?.architecture === "x86") return "macX64";
  } catch {
    // Browsers can withhold hints. Keep the chip guide and both download links.
  }
}

async function recommendInstaller(installers: HTMLElement, device: "mac" | "linux") {
  const linuxPackage = /Debian|Ubuntu/i.test(navigator.userAgent) ? "deb" : "appImage";
  const key = device === "mac" ? await macPackage() : linuxPackage;
  if (!key) return;
  const match = installers.querySelector(`[data-package="${key}"]`);
  if (match) {
    installers.prepend(match);
    match.classList.add("recommended");
  }
  const help = installers.querySelector<HTMLElement>(".chip-help");
  if (!help) return;
  if (match) help.hidden = true;
  else {
    const chip = key === "macArm64" ? "Apple silicon" : "Intel";
    help.textContent = `The ${chip} build for this Mac isn’t available yet.`;
    installers.prepend(help);
  }
}

export function bindDownloads(trigger: HTMLElement, dialog: HTMLDialogElement, onChange: () => void) {
  const list = dialog.querySelector<HTMLElement>(".platforms")!;
  // Finder stores one background per image. Change the actual links so keyboard
  // activation, copying a link and opening a new tab all use the same variant.
  const appearance = matchMedia("(prefers-color-scheme: dark)");
  for (const link of list.querySelectorAll<HTMLAnchorElement>("#install-mac a[data-dark-href]")) {
    const light = link.href;
    const dark = link.dataset.darkHref!;
    const sync = () => {
      link.href = appearance.matches ? dark : light;
    };
    appearance.addEventListener("change", sync);
    sync();
  }
  const device = platform();
  const detected = list.querySelector<HTMLButtonElement>("#device-" + device)!;
  list.prepend(detected.closest(".platform-row")!);
  const installers = list.querySelector<HTMLElement>(`#install-${device} .installers`);
  if (installers && (device === "mac" || device === "linux")) void recommendInstaller(installers, device);
  const buttons = Array.from(list.querySelectorAll("button"));
  const panels = buttons.map((button) => document.getElementById(button.getAttribute("aria-controls")!)!);

  function expand(current: HTMLButtonElement | null) {
    for (const [index, button] of buttons.entries()) {
      const expanded = button === current;
      button.setAttribute("aria-expanded", String(expanded));
      panels[index].inert = !expanded;
      panels[index].ariaHidden = String(!expanded);
    }
  }

  for (const [index, button] of buttons.entries()) {
    const panel = panels[index];
    button.addEventListener("click", async () => {
      const opening = panel.inert;
      expand(opening ? button : null);
      if (!opening) return;

      // On short screens, reveal the full row once the previous panel has folded away.
      await Promise.allSettled(panel.getAnimations().map((animation) => animation.finished));
      if (dialog.open && !panel.inert && dialog.scrollHeight > dialog.clientHeight) {
        button.closest(".platform-row")!.scrollIntoView({ block: "nearest" });
      }
    });
    button.addEventListener("keydown", (event) => {
      let target: number;
      if (event.key === "ArrowDown") target = (index + 1) % buttons.length;
      else if (event.key === "ArrowUp") target = (index + buttons.length - 1) % buttons.length;
      else if (event.key === "Home") target = 0;
      else if (event.key === "End") target = buttons.length - 1;
      else return;
      event.preventDefault();
      buttons[target].focus();
    });
  }
  function open() {
    expand(detected);
    detected.autofocus = true;
    dialog.showModal();
    detected.autofocus = false;
    dialog.scrollTop = 0;
    onChange();
  }
  trigger.addEventListener("click", open);
  dialog.querySelector(".close-downloads")!.addEventListener("click", () => dialog.close());
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) dialog.close();
  });
  dialog.addEventListener("close", () => {
    trigger.focus({ preventScroll: true });
    onChange();
  });
  return open;
}
