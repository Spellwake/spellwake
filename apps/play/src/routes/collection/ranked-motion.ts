import { useAtomValue } from "jotai";
import { useAllowsControlMotion } from "@spellwake/ui";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import { matchPreferences, readPreferences } from "../../match/table-panels";

export function useRankedMotion(): boolean {
  const { spikeFastMode } = readPreferences(useAtomValue(matchPreferences));
  return useAllowsControlMotion() && !spikeFastMode;
}

// Both surfaces render the same seal and cached deck box at different sizes.
// Measure the dialog before enqueue and the destination after the rail disappears.
const seal = "[data-seal]";
const box = '[data-box-still="ready"]';

export function measurePlayDialog(dialog: HTMLElement) {
  return {
    seal: dialog.querySelector(seal)?.getBoundingClientRect(),
    box: dialog.querySelector(box)?.getBoundingClientRect(),
  };
}

export type PlayOrigin = ReturnType<typeof measurePlayDialog>;

export function moveIntoSearch(scene: HTMLElement, origin: PlayOrigin) {
  function travel(
    selector: string,
    from: DOMRect | undefined,
    seconds: number,
  ) {
    const target = scene.querySelector(selector);
    if (!target || !from?.width || !from.height) return;
    const to = target.getBoundingClientRect();
    if (!to.width || !to.height) return;
    const x = from.left - to.left + (from.width - to.width) / 2;
    const y = from.top - to.top + (from.height - to.height) / 2;
    // Object-fit contain fits the square model inside a rectangular showcase.
    const scale =
      Math.min(from.width, from.height) / Math.min(to.width, to.height);
    return target.animate(
      [
        { transform: `translate(${x}px, ${y}px) scale(${scale})` },
        { transform: "none" },
      ],
      { duration: seconds * 1000, easing: cssEase(m.ease.travel) },
    );
  }

  const portrait = travel(
    `[data-search-seal] ${seal}`,
    origin.seal,
    m.duration.hero,
  );
  const deck = travel(box, origin.box, m.duration.hero - m.duration.feedback);
  return () => {
    portrait?.cancel();
    deck?.cancel();
  };
}
