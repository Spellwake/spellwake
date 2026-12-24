import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import { castAction, effectiveCastVariant, type CastDraft, type CastOffer } from "./cast-draft";

/** CompactSpellStack uses these design pixels before the table scales the pile. */
export const STACK_CARD = { width: 178, height: 249 };
export const STACK_PEEK = { y: 34, most: 5 };

interface RailBounds {
  width: number;
  height: number;
  ceiling: number;
  floor: number;
  anchor: { center: number } | { right: number };
  availableWidth: number;
  count: number;
  casting: boolean;
  compact?: boolean;
}

/** Center the actual faces. Captions live outside the measured card rectangles. */
export function stackColumn({
  width, height, ceiling, floor, anchor, availableWidth, count, casting, compact,
}: RailBounds) {
  const peeks = Math.min(Math.max(count - 1, 0), STACK_PEEK.most);
  const pile = count ? STACK_CARD.height + peeks * STACK_PEEK.y : 0;
  const gap = height < 540 ? 28 : 46;
  const between = casting && count ? gap : 0;
  const room = Math.max(1, floor - ceiling - between);
  const faces = pile + (casting ? STACK_CARD.height : 0);
  const scale = Math.min(
    Math.min(207, height * 0.24, availableWidth, width * 0.32) / STACK_CARD.width,
    room / Math.max(faces, STACK_CARD.height),
  );
  const cardWidth = STACK_CARD.width * scale;
  const cardHeight = STACK_CARD.height * scale;
  const left = "center" in anchor ? anchor.center - cardWidth / 2 : anchor.right - cardWidth;
  const x = Math.max(8, Math.min(left, width - 8 - cardWidth));
  // Casting and Stack are always distinct Foreground destinations, even on an
  // empty stack and on constrained short-landscape / compact-portrait viewports:
  // Stack anchors in the upper portion of [ceiling, floor] while Casting sits
  // cleanly lower so committing a spell visibly travels upward Casting -> Stack.
  const spare = Math.max(0, floor - ceiling - cardHeight);
  const emptyCastInset = Math.min(18, spare * 0.12);
  const castY = count
    ? Math.max(ceiling, floor - cardHeight)
    : Math.max(ceiling, floor - cardHeight - emptyCastInset);
  const stackExtent = (pile || STACK_CARD.height) * scale;
  const stackSpare = Math.max(0, floor - ceiling - stackExtent);
  const stackUpperAnchor =
    ceiling + Math.min(stackSpare * 0.34, Math.max(0, (height - stackExtent) / 2 - ceiling - 44));
  const stackY = casting && count
    ? Math.max(ceiling, castY - between - pile * scale)
    : Math.max(ceiling, Math.min(floor - stackExtent, stackUpperAnchor));
  return {
    stack: {
      x, y: stackY, scale,
      compactStack: compact && !casting
        ? { x: width - 8 - Math.min(112, width * 0.31), y: 8 }
        : undefined,
    },
    cast: { x, y: castY, scale },
  };
}

/** This local handle never enters a game command. */
export const PENDING_STACK_HANDLE = "cast:pending";

type Entry = PlayerSnapshot["stack"][number];

/** Last painted card bounds, in table-local CSS pixels. */
export type CastOrigin = { x: number; y: number; width?: number };

export function castOriginAtRelease(
  rect: { left: number; top: number; width: number; height: number } | undefined,
  x: number,
  y: number,
): CastOrigin {
  return rect && rect.width > 0 && rect.height > 0
    ? { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2, width: rect.width }
    : { x, y };
}

export type PendingSpell = {
  entry: Entry;
  zone: string;
  paySources: readonly string[];
  direct: boolean;
};

/** Capture the submitted choices before intermediate mana taps can change the offer. */
export function submittedSpell(
  draft: CastDraft,
  offer: CastOffer,
  source: Pick<PlayerObject, "zone">,
  viewerSeatId: string,
  direct: boolean,
): PendingSpell {
  const action = castAction(offer, draft);
  const cast = action.kind === "cast-with-resources" ? action : undefined;
  return {
    zone: source.zone,
    paySources: effectiveCastVariant(offer, draft).paySources,
    direct,
    entry: {
      handle: PENDING_STACK_HANDLE,
      controllerSeatId: viewerSeatId,
      sourceObject: draft.source,
      label: "Spell",
      ...(cast?.chosenX !== undefined ? { chosenX: cast.chosenX } : {}),
      ...(draft.modes.length ? { modes: [...draft.modes] } : {}),
      unavailableTargets: "0",
      targets: cast?.slotTargets?.flat() ?? cast?.permanentTargets ?? cast?.fixedTargets ??
        draft.targets.flatMap(target => target ? [target] : []),
    },
  };
}

/**
 * The source can have a new handle on the stack. Stop showing its local copy as
 * soon as it leaves the original zone, even if the command is still in flight.
 */
export function pendingInView(
  pending: PendingSpell | null,
  snapshot: Pick<PlayerSnapshot, "viewerSeatId" | "stack"> & {
    visibleObjects: readonly Pick<PlayerObject, "handle" | "zone">[];
  },
): PendingSpell | null {
  if (!pending || pending.entry.controllerSeatId !== snapshot.viewerSeatId)
    return null;
  const handle = pending.entry.sourceObject;
  return snapshot.visibleObjects.some(
    (object) => object.handle === handle && object.zone === pending.zone,
  ) && !snapshot.stack.some((entry) => entry.sourceObject === handle)
    ? pending
    : null;
}

/** Highlight only outstanding taps, including between two server-authored payments. */
export function remainingPaymentSources(
  handles: readonly string[],
  objects: readonly Pick<PlayerObject, "handle" | "tapped">[],
): readonly string[] {
  if (!handles.length) return [];
  const offered = new Set(handles);
  return objects
    .filter((object) => offered.has(object.handle) && !object.tapped)
    .map((object) => object.handle);
}

/** When the engine omits a trigger description, quote only a single visible
 * source reminder. Never choose among competing abilities or hidden faces. */
export function publicStackEffect(entry: Entry, source?: PlayerObject): string {
  if (entry.oracleText?.trim()) return entry.oracleText;
  if (entry.label !== "Triggered ability" || source?.identity.kind !== "known" ||
      source.faceDown || source.exiledFaceDown || source.abilities.filter(a => a.kind === "triggered").length !== 1) return "";
  const candidates = source.identity.characteristics.rulesText.split(/\r?\n/)
    .filter(line => /(?:^|\()(?:When(?:ever)? |At (?:the |your ))/i.test(line.trim()));
  return candidates.length === 1 ? candidates[0]!.trim() : "";
}

/** Resolve only an unambiguous, single printed mode list on the visible spell. */
export function stackModes(entry: Entry, source?: PlayerObject): string[] {
  if (!entry.modes?.length || entry.oracleText || source?.identity.kind !== "known") return [];
  const rules = source.identity.characteristics.rulesText;
  const groups = rules.match(/(?:^[ \t]*•[^\n]+(?:\r?\n|$))+/gm);
  if (groups?.length !== 1) return [];
  const bullets = groups[0]!.split("•").slice(1).map(text => text.trim());
  return entry.modes.every(i => bullets[i]) ? entry.modes.map(i => bullets[i]!) : [];
}

/** Borrow only the printed face of a public original. The copy keeps its own
 * stack identity, controller, choices and targets, even when copying a copy. */
export function stackFaceHandle(stack: readonly Entry[], entry: Entry): string | null {
  const seen = new Set<string>();
  let current = entry;
  while (current.copyOf) {
    if (seen.has(current.handle)) return null;
    seen.add(current.handle);
    const original = stack.find(item => item.handle === current.copyOf);
    if (!original) return null;
    current = original;
  }
  return current.sourceObject;
}

export function stackTag(entry: Entry, source?: PlayerObject): string | undefined {
  if (entry.copyOf) return entry.chosenX === undefined ? "Copy" : `Copy · X = ${entry.chosenX}`;
  if (entry.chosenX !== undefined) return `X = ${entry.chosenX}`;
  if (!entry.modes?.length) return undefined;
  const effects = stackModes(entry, source);
  if (effects.length === 1) {
    const short = /^Target creature gains ([a-z ]+) until end of turn\.$/i.exec(effects[0]!)?.[1]
      ?? effects[0]!.replace(/\.$/, "");
    if (short.length > 0 && short.length <= 13) return short[0]!.toUpperCase() + short.slice(1);
  }
  return entry.modes.length === 1 ? `Mode ${entry.modes[0]! + 1}` : `${entry.modes.length} modes`;
}

/** Keep the same identity in inspection, target lists and accessible summaries. */
export function stackIdentity(stack: readonly Entry[], handle: string, objects: ReadonlyMap<string, PlayerObject>) {
  const index = stack.findIndex(item => item.handle === handle);
  const entry = stack[index];
  if (!entry) return undefined;
  const face = stackFaceHandle(stack, entry);
  const source = face ? objects.get(face) : undefined;
  const name = source?.identity.kind === "known" ? source.identity.characteristics.name : entry.label;
  return [name, stackTag(entry, source), `#${stack.length - index}`].filter(Boolean).join(" · ");
}

/** Only refer to public names and keep repeated choices in their committed order. */
export function stackDetails(
  entry: Entry,
  objectName: (handle: string) => string | undefined,
  targetName: (target: Entry["targets"][number]) => string | undefined,
  source?: PlayerObject,
): string[] {
  const lines: string[] = [];
  if (entry.chosenX !== undefined) lines.push(`X = ${entry.chosenX}`);
  const modes = stackModes(entry, source);
  if (modes.length) lines.push(...modes);
  else if (entry.modes?.length)
    lines.push(`${entry.modes.length === 1 ? "Mode" : "Modes"} ${entry.modes.map((mode) => mode + 1).join(", ")}`);
  const contributors = entry.visibleContributors?.flatMap((handle) => objectName(handle) ?? []);
  if (contributors?.length) lines.push(`Contributed by ${contributors.join(", ")}`);
  const targets = entry.targets.flatMap((target) => targetName(target) ?? []);
  if (targets.length) lines.push(`Targeting ${targets.join(", ")}`);
  if (entry.unavailableTargets !== "0")
    lines.push(`${entry.unavailableTargets} ${entry.unavailableTargets === "1" ? "target" : "targets"} unavailable`);
  return lines;
}

/** Only a title strip remains visible behind the next spell. A scrolled-out
 * strip must not borrow the visible face of the spell covering it. */
export function stackVisibleBand(
  card: { top: number; bottom: number },
  nextTop?: number,
  clip?: { top: number; bottom: number },
) {
  const top = Math.max(card.top, clip?.top ?? card.top);
  const bottom = Math.min(card.bottom, nextTop ?? card.bottom, clip?.bottom ?? card.bottom);
  return bottom > top ? { top, bottom } : null;
}

/** Arc around the left side so overlapping stack faces still have a visible link. */
export function stackLink(
  source: { left: number; top: number; width: number; height: number },
  target: { left: number; top: number; width: number; height: number },
): [[number, number], [number, number], [number, number], [number, number]] {
  const x = source.left + source.width / 2;
  const y = source.top + source.height / 2;
  const tx = target.left + target.width / 2;
  const ty = target.top + target.height / 2;
  // Curve past the metadata tab before turning toward the exposed title.
  // A cubic with both controls on the same edge reaches 75% of that offset.
  const width = Math.max(source.width, target.width);
  const left = Math.min(x, tx);
  const reach = Math.min(width * 1.65, Math.max(0, left - 16) / 0.75);
  const edge = reach >= width ? left - reach : Math.max(x, tx) + width * 1.12;
  return [
    [x, y],
    [edge, y + source.height * 0.25],
    [edge, ty - Math.max(target.height * 0.45, source.height * 0.20)],
    [tx, ty],
  ];
}
