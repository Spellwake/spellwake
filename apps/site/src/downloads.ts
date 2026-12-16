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

export function bindDownloads(trigger: HTMLElement, dialog: HTMLDialogElement, onChange: () => void) {
  const list = dialog.querySelector<HTMLElement>(".platforms")!;
  const detected = list.querySelector<HTMLButtonElement>("#device-" + platform())!;
  list.prepend(detected.closest(".platform-row")!);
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
  trigger.addEventListener("click", () => {
    expand(detected);
    detected.autofocus = true;
    dialog.showModal();
    detected.autofocus = false;
    dialog.scrollTop = 0;
    onChange();
  });
  dialog.querySelector(".close-downloads")!.addEventListener("click", () => dialog.close());
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) dialog.close();
  });
  dialog.addEventListener("close", () => {
    trigger.focus({ preventScroll: true });
    onChange();
  });
}
