import type { PlayerSnapshot } from "@spellwake/application-contracts";
import type { CardFrameAccent } from "@spellwake/card-renderer";
import { scryfallImage } from "../data/scryfall-images";
import type { ViewerEmblem } from "./action-wiring";

export type TabletopHelperKind = "emblem" | "monarch" | "city-blessing";

export type TabletopHelperCard = {
  readonly key: string;
  readonly seatId: string;
  readonly kind: TabletopHelperKind;
  readonly name: string;
  readonly typeLine: string;
  readonly oracleText: string;
  readonly frameAccent: CardFrameAccent;
  readonly artUrl?: string | undefined;
  readonly emblemIndex?: number | undefined;
  readonly activatable?: boolean | undefined;
};

const MONARCH_ART_URL =
  scryfallImage("0e259db1-14db-4314-998c-6a076a28d8cb", "art_crop") ?? undefined;
const CITY_BLESSING_ART_URL =
  scryfallImage("642c6354-4dab-45c9-a1a6-57bd16f16e30", "art_crop") ?? undefined;
const EMBLEM_ART_URL =
  scryfallImage("e568fd9d-5800-4eeb-87c6-7c33dc14f81d", "art_crop") ?? undefined;

function formatSignedBonus(value: string | number): string {
  const num = Number(value);
  if (Number.isFinite(num)) return num >= 0 ? `+${num}` : String(num);
  const text = String(value).trim();
  return text.startsWith("+") || text.startsWith("-") ? text : `+${text}`;
}

export function emblemOracleText(emblem: ViewerEmblem): string {
  switch (emblem.kind) {
    case "sacrifice-creature-gain-life-draw":
      return "{1}{B}, Sacrifice a creature: You gain X life and draw X cards, where X is the sacrificed creature's toughness.";
    case "prevent-all-but-one":
      return "If a source would deal damage to you, prevent all but 1 of that damage.";
    case "loyalty-any-turn":
      return "You may activate loyalty abilities of planeswalkers you control on any player's turn any time you could cast an instant.";
    case "return-fallen-artifacts":
      return "At the beginning of your end step, return all artifact cards that were put into your graveyard from the battlefield this turn to the battlefield.";
    case "unlimited-hand-with-graveyard-return":
      return "You have no maximum hand size.\nAt the beginning of your end step, return target card from your graveyard to your hand.";
    case "upkeep-damage":
      return `At the beginning of each opponent's upkeep, this emblem deals ${emblem.amount} damage to that player.`;
    case "spellcast-damage":
      return `Whenever you cast a spell, this emblem deals ${emblem.amount} damage to any target.`;
    case "controlled-creature-bonus": {
      const bonus = `${formatSignedBonus(emblem.power)}/${formatSignedBonus(emblem.toughness)}`;
      const keywords = emblem.keywords.length
        ? ` and have ${emblem.keywords.join(", ")}`
        : "";
      return `Creatures you control get ${bonus}${keywords}.`;
    }
    case "authored":
      return emblem.label;
  }
}

function emblemAccent(emblem: ViewerEmblem): CardFrameAccent {
  switch (emblem.kind) {
    case "upkeep-damage":
    case "spellcast-damage":
      return "R";
    case "sacrifice-creature-gain-life-draw":
      return "B";
    case "prevent-all-but-one":
    case "controlled-creature-bonus":
      return "W";
    case "unlimited-hand-with-graveyard-return":
    case "loyalty-any-turn":
      return "U";
    case "return-fallen-artifacts":
    case "authored":
      return "gold";
  }
}

/** Collect all physical tabletop helper cards (Emblems, Monarch, City's Blessing) for one seat. */
export function collectSeatHelperCards(
  player: PlayerSnapshot["players"][number] | undefined,
): TabletopHelperCard[] {
  if (!player) return [];
  const helpers: TabletopHelperCard[] = [];
  if (player.monarch) {
    helpers.push({
      key: `${player.seatId}:helper:monarch`,
      seatId: player.seatId,
      kind: "monarch",
      name: "The Monarch",
      typeLine: "Designation",
      oracleText:
        "At the beginning of your end step, draw a card.\nWhenever a creature deals combat damage to the monarch, its controller becomes the monarch.",
      frameAccent: "gold",
      artUrl: MONARCH_ART_URL,
    });
  }
  if (player.cityBlessing) {
    helpers.push({
      key: `${player.seatId}:helper:city-blessing`,
      seatId: player.seatId,
      kind: "city-blessing",
      name: "City's Blessing",
      typeLine: "Designation",
      oracleText: "For the rest of the game, you have the city's blessing.",
      frameAccent: "gold",
      artUrl: CITY_BLESSING_ART_URL,
    });
  }
  for (let idx = 0; idx < (player.emblems?.length ?? 0); idx += 1) {
    const emblem = player.emblems![idx]!;
    helpers.push({
      key: `${player.seatId}:helper:emblem:${idx}`,
      seatId: player.seatId,
      kind: "emblem",
      name: "Emblem",
      typeLine: "Emblem",
      oracleText: emblemOracleText(emblem),
      frameAccent: emblemAccent(emblem),
      artUrl: EMBLEM_ART_URL,
      emblemIndex: idx,
      activatable: emblem.kind === "sacrifice-creature-gain-life-draw",
    });
  }
  return helpers;
}

export function collectAllHelperCards(
  snapshot: PlayerSnapshot,
): TabletopHelperCard[] {
  const out: TabletopHelperCard[] = [];
  for (const player of snapshot.players) {
    out.push(...collectSeatHelperCards(player));
  }
  return out;
}
