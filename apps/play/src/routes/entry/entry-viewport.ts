/** Keep the field and its submit action together above an on-screen keyboard.
 * Only resize the entry scroller. The layout viewport (and table) stay put. */
export function followEntryKeyboard(scene: HTMLElement) {
  const viewport = window.visualViewport;
  if (!viewport || !window.matchMedia("(pointer: coarse)").matches) return undefined;

  let frame = 0;
  const update = () => {
    const top = viewport.offsetTop;
    const bottom = Math.max(0, window.innerHeight - viewport.height - top);
    // Never fight pinch zoom, browser chrome or the OS's own panning.
    if (Math.abs(viewport.scale - 1) > 0.01 || top + bottom < 100) {
      scene.style.removeProperty("margin-top");
      scene.style.removeProperty("margin-bottom");
      return;
    }
    scene.style.marginTop = `${top}px`;
    scene.style.marginBottom = `${bottom}px`;
    const field = document.activeElement;
    if (!(field instanceof HTMLInputElement) || !scene.contains(field)) return;
    const input = field.getBoundingClientRect();
    const submit = field.form?.querySelector('button[type="submit"]')?.getBoundingClientRect();
    const area = scene.getBoundingClientRect();
    const end = submit && submit.bottom - input.top <= area.height - 24 ? submit.bottom : input.bottom;
    if (input.top < area.top + 12) scene.scrollTop += input.top - area.top - 12;
    else if (end > area.bottom - 12) scene.scrollTop += end - area.bottom + 12;
  };
  const schedule = () => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(update);
  };
  schedule();
  viewport.addEventListener("resize", schedule);
  viewport.addEventListener("scroll", schedule);
  scene.addEventListener("focusin", schedule);
  return () => {
    cancelAnimationFrame(frame);
    viewport.removeEventListener("resize", schedule);
    viewport.removeEventListener("scroll", schedule);
    scene.removeEventListener("focusin", schedule);
  };
}
