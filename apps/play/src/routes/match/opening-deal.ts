import { controlMotion } from "@spellwake/ui/motion";

export function homeLibrary(element: Element) {
  return element
    .closest("[data-opening]")
    ?.parentElement?.querySelector("[data-home-library]");
}

// Portrait screens lay the cards flat. Land at the rendered slot's angle.
function slotAngle(card: HTMLElement) {
  const transform = getComputedStyle(card).transform;
  if (transform === "none") return 0;
  const { a, b } = new DOMMatrixReadOnly(transform);
  return (Math.atan2(b, a) * 180) / Math.PI;
}

/** Deal the actual inspectable buttons. Backwards fill holds undealt cards
 * at the pile, then releases transforms to hover and focus on landing. */
export function dealOpeningCards(hand: HTMLElement): void {
  const source = homeLibrary(hand)?.getBoundingClientRect();
  if (!source?.width || !source.height) return;
  const cards = Array.from(
    hand.querySelectorAll<HTMLButtonElement>(":scope > button"),
    (card) => ({
      card,
      slot: card.getBoundingClientRect(),
      width: card.offsetWidth,
      height: card.offsetHeight,
      angle: slotAngle(card),
      flip: !!card.querySelector("[data-deal-back]"),
    }),
  );
  const duration = 3 * controlMotion.settle * 1000;
  const stagger = duration / Math.max(7, cards.length);
  const easing = "cubic-bezier(0.26, 0.46, 0.25, 1)";

  // Measure the whole hand before writing transforms. Slot positions also
  // account for the second row on portrait displays.
  cards.forEach(({ card, slot, flip, width, height, angle }, index) => {
    if (!slot.width || !slot.height) return;
    const x = source.left + source.width / 2 - slot.left - slot.width / 2;
    const y = source.top + source.height / 2 - slot.top - slot.height / 2;
    const scale = source.width / width;
    const pitch = Math.acos(Math.min(1, source.height / (height * scale)));
    const lift = Math.min(slot.height * 0.24, Math.hypot(x, y) * 0.2);
    const pose = (
      remaining: number,
      rise: number,
      turn: number,
      tilt: number,
    ) =>
      `translate(${x * remaining}px, ${y * remaining - rise}px) ` +
      `perspective(${height * 4}px) rotateZ(${tilt + angle * (1 - remaining)}deg) rotateX(${pitch * remaining}rad) ` +
      `rotateY(${flip ? turn : 0}deg) scale(${1 + (scale - 1) * remaining})`;
    card.animate(
      [
        { transform: pose(1, 0, 180, 0), opacity: 0 },
        { transform: pose(0.98, lift * 0.12, 177, -1), opacity: 1, offset: 0.05 },
        {
          transform: pose(0.62, lift, 148, -5),
          offset: 0.43,
        },
        { transform: pose(0.12, lift * 0.45, 22, 2), offset: 0.87 },
        { transform: pose(0, 0, 0, 0) },
      ],
      { delay: index * stagger, duration, easing, fill: "backwards" },
    );
  });
}
