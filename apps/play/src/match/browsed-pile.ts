import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import { publicFace, seatBoard } from "./table-model";

export type StackBrowserCard = {
  id: string;
  object: PlayerObject | null;
  faceUp: boolean;
  playable?: boolean;
  planarName?: string;
  schemeName?: string;
  /** A stack ability can have a public description without a visible source card. */
  fallbackTitle?: string | undefined;
  fallbackSubtitle?: string | undefined;
};

export type SharedPile = {
  zone: "graveyard" | "exile";
  seatId: string;
  owner: string;
  graveyard: number;
  exile: number;
};
type DisplayPile = { title: string; cards: readonly StackBrowserCard[]; shared?: SharedPile };
export type BrowsedPile =
  { zone: "library" | "graveyard" | "exile" | "planar" | "scheme"; seatId: string; back?: string | undefined } | DisplayPile;

function fromObject(
  object: PlayerObject,
  playable?: ReadonlySet<string>,
): StackBrowserCard {
  const faceUp = publicFace(object);
  return {
    id: object.handle,
    object: faceUp ? object : null,
    faceUp,
    playable: faceUp && (playable?.has(object.handle) ?? false),
  };
}

/** Group members are supplied in display order, including a host before its attachments. */
export function groupPile(
  title: string,
  objects: readonly PlayerObject[],
): BrowsedPile {
  return { title, cards: objects.map((object) => fromObject(object)) };
}

/** Resolve public cards from the current projection. A concealed slot never carries card data. */
export function browsePile(
  snapshot: PlayerSnapshot,
  pile: BrowsedPile,
  seatNames: ReadonlyMap<string, string>,
  playable?: ReadonlySet<string>,
  spectating = false,
): DisplayPile {
  const byHandle = new Map(
    snapshot.visibleObjects.map((object) => [object.handle, object]),
  );
  if ("cards" in pile) {
    // Objects can leave the viewer's projection while a stack or group is open.
    const cards = pile.cards.map((card) => {
      if (!card.object) return card;
      const current = byHandle.get(card.object.handle);
      if (!current || !card.faceUp || current.zone !== card.object.zone)
        return { id: card.id, object: null, faceUp: false };
      return { ...card, ...fromObject(current, playable), id: card.id };
    });
    return { title: pile.title, cards };
  }
  const { seatId, zone } = pile;
  if (zone === "planar" || zone === "scheme") {
    // Shared discards have public names but no playable object handles.
    const planar = zone === "planar";
    const departed = planar ? snapshot.planechase?.departed : snapshot.archenemy?.departed;
    return {
      title: planar ? "Planar discard" : "Scheme discard",
      cards: (departed ?? []).map((name, index) => ({
        id: `${zone}:${index}:${name}`, faceUp: true, object: null,
        ...(planar ? { planarName: name } : { schemeName: name }),
        fallbackTitle: name,
      })).reverse(),
    };
  }
  const name = seatNames.get(seatId);
  const title =
    !spectating && seatId === snapshot.viewerSeatId
      ? `Your ${zone}`
      : name
        ? `${name}’s ${zone}`
        : zone.charAt(0).toUpperCase() + zone.slice(1);
  const board = seatBoard(snapshot, seatId);
  if (zone !== "library") {
    // The table renders the most recent addition, at the end of each zone, on top.
    return {
      title,
      shared: {
        zone, seatId,
        owner: name ?? (!spectating && seatId === snapshot.viewerSeatId ? "You" : "Player"),
        graveyard: board.graveyard.length,
        exile: board.exile.length,
      },
      cards: board[zone]
        .map((object) => fromObject(object, playable))
        .reverse(),
    };
  }
  const library = snapshot.zones.find(
    (entry) => entry.zoneType === zone && entry.ownerSeatId === seatId,
  );
  const handles =
    library && library.visibility !== "hidden" ? library.objects : [];
  return {
    title,
    cards: Array.from(
      { length: Math.max(board.libraryCount, handles.length) },
      (_, index) => {
        const handle = handles[index];
        const object = handle ? byHandle.get(handle) : undefined;
        return object
          ? fromObject(object, playable)
          : { id: `lib:${seatId}:${index}`, object: null, faceUp: false };
      },
    ),
  };
}
