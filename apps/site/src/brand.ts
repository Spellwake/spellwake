import type { AnimationItem } from "lottie-web/build/player/lottie_light";

// Match the app's header: loop the two ribbon passes and take the shorter way home.
export function bindBrandMotion(host: HTMLElement, reduced: MediaQueryList, moduleUrl: string) {
  let animation: AnimationItem | undefined;
  let hovered = false;
  function destroy() {
    animation?.destroy();
    animation = undefined;
  }
  function active() {
    return hovered || host.matches(":focus-visible");
  }
  async function update() {
    if (reduced.matches) return destroy();
    if (!animation) {
      if (!active()) return;
      try {
        const { createRibbon }: typeof import("./ribbon") = await import(moduleUrl);
        if (animation || reduced.matches || !active()) return;
        animation = createRibbon(host.querySelector("span")!);
      } catch (error) {
        console.warn("Keeping the static mark.", error);
        return;
      }
      animation.setSpeed(5 / 3);
      animation.addEventListener("complete", () => animation?.goToAndStop(0, true));
    }
    animation.setLoop(active());
    const { currentFrame, totalFrames } = animation;
    if (!active() && (currentFrame <= 1 || currentFrame >= totalFrames - 1)) {
      animation.goToAndStop(0, true);
      return;
    }
    animation.setDirection(active() || currentFrame >= totalFrames / 2 ? 1 : -1);
    animation.play();
  }
  host.addEventListener("pointerenter", (event) => {
    hovered = event.pointerType !== "touch";
    update();
  });
  host.addEventListener("pointerleave", () => {
    hovered = false;
    update();
  });
  host.addEventListener("focus", update);
  host.addEventListener("blur", update);
  host.closest("dialog")?.addEventListener("close", () => {
    hovered = false;
    destroy();
  });
  reduced.addEventListener("change", update);
}
