import { controlMotion } from "@spellwake/ui/motion";

export function homeLibrary(element: Element) {
  return element
    .closest("[data-opening]")
    ?.parentElement?.querySelector("[data-home-library]");
}

/** Deal the actual inspectable buttons. Backwards fill holds undealt cards
 * at the pile, then releases transforms to hover and focus on landing. */
export function dealOpeningCards(hand: HTMLElement): void {
  const source = homeLibrary(hand)?.getBoundingClientRect();
  if (!source?.width || !source.height) return;
  const cards = Array.from(hand.children, (card) => ({
    card,
    slot: card.getBoundingClientRect(),
    flip: !!card.querySelector("[data-deal-back]"),
  }));
  const duration = 2 * controlMotion.settle * 1000;
  const stagger = duration / Math.max(6, cards.length - 1);
  const easing = `cubic-bezier(${controlMotion.ease.join(",")})`;

  // Measure the whole hand before writing transforms. Slot positions also
  // account for the second row on portrait displays.
  cards.forEach(({ card, slot, flip }, index) => {
    if (!slot.width || !slot.height) return;
    const x = source.left + source.width / 2 - slot.left - slot.width / 2;
    const y = source.top + source.height / 2 - slot.top - slot.height / 2;
    const scale = source.width / slot.width;
    const pitch = Math.acos(Math.min(1, source.height / (slot.height * scale)));
    const lift = Math.min(slot.height * 0.24, Math.hypot(x, y) * 0.2);
    const pose = (
      remaining: number,
      rise: number,
      turn: number,
      tilt: number,
    ) =>
      `translate(${x * remaining}px, ${y * remaining - rise}px) ` +
      `perspective(${slot.height * 4}px) rotateZ(${tilt}deg) rotateX(${pitch * remaining}rad) ` +
      `rotateY(${flip ? turn : 0}deg) scale(${1 + (scale - 1) * remaining})`;
    card.animate(
      [
        { transform: pose(1, 0, 180, 0), visibility: "hidden" },
        {
          transform: pose(0.62, lift, 148, -5),
          visibility: "visible",
          offset: 0.56,
        },
        { transform: pose(0.12, lift * 0.45, 22, 2), offset: 0.94 },
        { transform: pose(0, 0, 0, 0) },
      ],
      { delay: index * stagger, duration, easing, fill: "backwards" },
    );
  });
}
