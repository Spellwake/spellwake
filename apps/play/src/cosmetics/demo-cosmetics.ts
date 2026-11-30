import { useEffect, useRef, useState } from "react";
import { useAtom, useAtomValue } from "jotai";
import { atomWithStorage } from "jotai/utils";
import { ALL_PLAYMATS } from "spellwake-renderer-benchmark/playmats";
import { succeeded } from "../decks/deck-sources";
import { APPROVED_COSMETIC_ITEMS } from "./approved-catalog";
import {
  PLAYMAT_EFFECTS,
  PREVIEW_PLAYMAT_EFFECT_IDS,
} from "./playmat-effects";
import {
  ALL_WEAR_EFFECTS,
  PREVIEW_CARD_EFFECT_IDS,
  PREVIEW_SLEEVE_EFFECT_IDS,
} from "./wear-effects";
import {
  COSMETIC_KINDS,
  type AppearanceOptions,
  type CheckoutNotice,
  type CosmeticKind,
  type CosmeticsSource,
  type DefaultSelection,
  type DefaultSettingsSource,
  type ShopItem,
} from "./cosmetic-sources";

/**
 * The local preview of cosmetics, backed by the approved 2026-11-27 cosmetics
 * catalog (sleeves, card backs, polyhedral dice sets, Patreon collector suites,
 * featured playmats, procedural playmats, and condition/surface effects).
 * Nothing here reaches an account or a payment provider.
 */
const ITEMS: readonly ShopItem[] = [
  ...APPROVED_COSMETIC_ITEMS,
  // Procedural Brand and Tactile Material playmats (excluding unexported art-painting JPEGs).
  ...ALL_PLAYMATS.filter((entry) => entry.group !== "art").map(
    (entry): ShopItem => ({
      id: entry.previewId,
      name: entry.name,
      kind: "playmat",
      look: { playmat: { id: entry.slug } },
      isOwned: false,
      isSold: true,
      price: entry.priceLabel,
    }),
  ),
  // Card & sleeve condition effects: Near Mint (default) and Lightly Played are free;
  // Moderately Played, Heavily Played, Damaged, and Unplayable are sold at $2.99 each.
  ...ALL_WEAR_EFFECTS.map((entry): ShopItem => ({
    id: entry.previewId,
    name: entry.name,
    kind: entry.kind,
    look: { wear: { target: entry.target, tier: entry.tier } },
    isOwned: entry.isFree,
    isSold: !entry.isFree,
    price: entry.priceLabel,
  })),
  // Playmat effects: Clean is free by default; the 7 paid effects span $0.49 to $1.49.
  ...PLAYMAT_EFFECTS.map((entry): ShopItem => ({
    id: entry.previewId,
    name: entry.name,
    kind: "playmat_effect",
    look: { playmatEffect: { id: entry.id } },
    isOwned: entry.isFree,
    isSold: !entry.isFree,
    price: entry.priceLabel,
  })),
  // The preview has no pets to show yet, so the category holds only None.
];
const OPTIONAL: readonly CosmeticKind[] = ["playmat", "pet"];
const id = (kind: CosmeticKind, name: string): string =>
  `preview-${kind}-${name.toLowerCase()}`;
const FIRST_DEFAULTS: DefaultSelection = {
  sleeve: id("sleeve", "Classic"),
  back: id("back", "Classic"),
  dice: id("dice", "Ivory"),
  playmat: null,
  card_effect: PREVIEW_CARD_EFFECT_IDS.nm,
  sleeve_effect: PREVIEW_SLEEVE_EFFECT_IDS.nm,
  playmat_effect: PREVIEW_PLAYMAT_EFFECT_IDS.clean,
  pet: null,
};

function normalizeDefaults(saved: Partial<DefaultSelection>): DefaultSelection {
  return {
    sleeve: saved.sleeve ?? FIRST_DEFAULTS.sleeve,
    back: saved.back ?? FIRST_DEFAULTS.back,
    dice: saved.dice ?? FIRST_DEFAULTS.dice,
    playmat: saved.playmat ?? null,
    card_effect: saved.card_effect ?? FIRST_DEFAULTS.card_effect,
    sleeve_effect: saved.sleeve_effect ?? FIRST_DEFAULTS.sleeve_effect,
    playmat_effect: saved.playmat_effect ?? FIRST_DEFAULTS.playmat_effect,
    pet: saved.pet ?? null,
  };
}

const ownedAtom = atomWithStorage<string[]>(
  "spellwake:cosmetics:demo:owned:v1",
  [],
);
const defaultsAtom = atomWithStorage<DefaultSelection>(
  "spellwake:cosmetics:demo:defaults:v1",
  FIRST_DEFAULTS,
);

/** Read the preview's saved appearance without loading its cosmetic shop. */
export function useDemoDefaults(): DefaultSelection {
  return normalizeDefaults(useAtomValue(defaultsAtom));
}
const pause = (ms: number): Promise<void> =>
  new Promise((resolve) => window.setTimeout(resolve, ms));

function useItems(): { items: ShopItem[]; own: (itemId: string) => void } {
  const [bought, setBought] = useAtom(ownedAtom);
  return {
    items: ITEMS.map((entry) =>
      bought.includes(entry.id) ? { ...entry, isOwned: true } : entry,
    ),
    own: (itemId) =>
      setBought((current) =>
        current.includes(itemId) ? current : [...current, itemId],
      ),
  };
}

export function useDemoDefaultSettings(): DefaultSettingsSource {
  const { items } = useItems();
  const [rawSaved, setSaved] = useAtom(defaultsAtom);
  const saved = normalizeDefaults(rawSaved);
  return {
    status: "ready",
    categories: COSMETIC_KINDS,
    optional: OPTIONAL,
    options: { state: "ready", items: items.filter((entry) => entry.isOwned) },
    saved,
    save: async (selection) => {
      await pause(600);
      setSaved(normalizeDefaults(selection));
      return succeeded(undefined);
    },
  };
}

export function useDemoCosmetics(): CosmeticsSource {
  const { items, own } = useItems();
  const [chosen, setChosen] = useState<string | null>(null);
  const [notice, setNotice] = useState<CheckoutNotice | null>(null);
  const [isBusy, setIsBusy] = useState(false);
  const isOpen = useRef(true);
  useEffect(() => {
    isOpen.current = true;
    return () => {
      isOpen.current = false;
    };
  }, []);
  const say = (text: string, kind: CheckoutNotice["kind"]): void => {
    if (isOpen.current) setNotice({ text, kind });
  };
  return {
    status: "ready",
    categories: COSMETIC_KINDS,
    state: "ready",
    items,
    checkout: {
      choose: (itemId) => {
        setChosen(itemId);
        if (!isBusy) setNotice(null);
      },
      isBusy,
      notice,
      // Walks the approved steps with nothing behind them: no page opens and no money moves.
      buy: () => {
        const target = items.find((entry) => entry.id === chosen);
        if (!target || target.isOwned || !target.isSold || isBusy) return;
        setIsBusy(true);
        void (async () => {
          say("Opening checkout…", "working");
          await pause(900);
          say("Checkout opened.", "working");
          await pause(1400);
          say("Checking purchase…", "working");
          await pause(1200);
          own(target.id);
          say("Cosmetic added.", "result");
          if (isOpen.current) setIsBusy(false);
        })();
      },
    },
  };
}

/**
 * What a preview deck's appearance is chosen from, and the saved defaults a
 * new deck, or one saved before decks had an appearance, starts with.
 */
export function useDemoAppearance(): {
  options: AppearanceOptions;
  defaults: DefaultSelection;
} {
  const { items } = useItems();
  const [rawDefaults] = useAtom(defaultsAtom);
  return {
    options: {
      categories: COSMETIC_KINDS,
      optional: OPTIONAL,
      items: { state: "ready", items: items.filter((entry) => entry.isOwned) },
    },
    defaults: normalizeDefaults(rawDefaults),
  };
}
