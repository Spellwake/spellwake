import lottie from "lottie-web/build/player/lottie_light";

// Each player mutates its own copy of the bundled paths.
declare const RIBBON_JSON: string;

export function createRibbon(container: HTMLElement) {
  return lottie.loadAnimation({
    container,
    renderer: "svg",
    animationData: JSON.parse(RIBBON_JSON),
    autoplay: false,
    loop: true,
  });
}
