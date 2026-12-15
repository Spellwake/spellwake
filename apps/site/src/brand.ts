import lottie, { type AnimationItem } from "lottie-web/build/player/lottie_light";

// Match the app's header: loop the two ribbon passes and take the shorter way home.
export function bindBrandMotion(button: HTMLElement, reduced: MediaQueryList) {
  let animation: AnimationItem | undefined;
  let hovered = false;
  function update() {
    if (reduced.matches) {
      animation?.destroy();
      animation = undefined;
      return;
    }
    const active = hovered || button.matches(":focus-visible");
    if (!animation) {
      if (!active) return;
      animation = lottie.loadAnimation({
        container: button.querySelector("span")!,
        renderer: "svg",
        animationData: JSON.parse(document.getElementById("brand-motion")!.textContent!),
        autoplay: false,
        loop: true,
      });
      animation.setSpeed(5 / 3);
      animation.addEventListener("complete", () => animation?.goToAndStop(0, true));
    }
    animation.setLoop(active);
    const { currentFrame, totalFrames } = animation;
    if (!active && (currentFrame <= 1 || currentFrame >= totalFrames - 1)) {
      animation.goToAndStop(0, true);
      return;
    }
    animation.setDirection(active || currentFrame >= totalFrames / 2 ? 1 : -1);
    animation.play();
  }
  button.addEventListener("pointerenter", (event) => {
    hovered = event.pointerType !== "touch";
    update();
  });
  button.addEventListener("pointerleave", () => {
    hovered = false;
    update();
  });
  button.addEventListener("focus", update);
  button.addEventListener("blur", update);
  reduced.addEventListener("change", update);
}
