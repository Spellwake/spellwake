import { useEffect, useMemo, useRef, useState } from "react";
import { useAtom } from "jotai";
import { atomWithStorage } from "jotai/utils";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { isTauri } from "@tauri-apps/api/core";
import type {
  AppearanceSelection,
  CosmeticSummary,
} from "@spellwake/application-contracts";
import {
  ALL_COSMETIC_DICE_3D_SPECS,
  STORE_DICE_CANONICAL_IDS,
  WICK_ID,
  resolveDice3DSpec,
} from "@spellwake/game-scene";
import {
  FEATURED_STORE_PLAYMATS,
  PATREON_PLAYMATS,
  resolvePlaymat,
} from "spellwake-renderer-benchmark/playmats";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../data/account";
import { useCheckout } from "../data/checkout";
import { useCosmeticCatalogue } from "../data/cosmetics";
import { useProfileDefaultsCommand } from "../data/profile-defaults";
import {
  failed,
  succeeded,
  type Outcome,
  type SourceGap,
} from "../decks/deck-sources";
import { openNativeCheckout } from "../lib/checkout";
import { MAGIC_CARD_BACK_ID } from "./card-backs";
import {
  LOCKED_SLEEVE_AND_BACK_SPECS,
  PATREON_SLEEVE_AND_BACK_SPECS,
  STORE_SLEEVE_AND_BACK_CANONICAL_IDS,
  resolveSleeve3DSpec,
} from "./sleeve-catalog";
import {
  PLAYMAT_EFFECT_CANONICAL_IDS,
  connectedPlaymatEffectDefaultAtom,
  resolvePlaymatEffect,
} from "./playmat-effects";
import {
  CARD_EFFECT_CANONICAL_IDS,
  SLEEVE_EFFECT_CANONICAL_IDS,
  connectedWearDefaultsAtom,
  resolveWearEffect,
  type ConnectedWearDefaults,
} from "./wear-effects";
import {
  firstChoice,
  type AppearanceOptions,
  type CheckoutNotice,
  type CosmeticItem,
  type CosmeticKind,
  type CosmeticsSource,
  type DefaultSelection,
  type ShopItem,
} from "./cosmetic-sources";

/**
 * The signed-in account's cosmetics, through the application API. These hooks
 * combine the catalogue with bundled store listings and journaled commands.
 *
 * - Artwork: built-in backs and wear effects have known visuals. Other picker
 *   choices use the catalogue name and kind.
 * - Prices: read from the rich catalogue when available; hosted checkout shows
 *   the authoritative price before payment.
 * - Pets: Wick follows the same paid listing and hosted checkout flow as other store items.
 */
const CATEGORIES: readonly CosmeticKind[] = [
  "sleeve",
  "back",
  "dice",
  "playmat",
];
const CATEGORIES_WITH_EFFECTS: readonly CosmeticKind[] = [
  "sleeve",
  "back",
  "dice",
  "playmat",
  "card_effect",
  "sleeve_effect",
  "playmat_effect",
];
const SAVE_FAILED = "Couldn’t save defaults.";
const SAVE_UNCONFIRMED = "Couldn’t confirm defaults.";
/** Local preference when a player chooses None for sleeve before the backend nullable-sleeve migration is deployed. */
const localSleeveNoneAtom = atomWithStorage<boolean>(
  "spellwake.cosmetics.sleeve-none.v1",
  false,
);
/** Total tries at settling one save, the first included. */
const SAVE_ATTEMPTS = 3;
const pause = (ms: number): Promise<void> =>
  new Promise((resolve) => window.setTimeout(resolve, ms));

const PATREON_MEMBERSHIP_URL = "https://www.patreon.com/spellwake/membership";

const PATREON_TIER_INFO: ReadonlyArray<{
  prefix: string;
  rank: 1 | 2 | 3 | 4 | 5;
  badge: string;
  envKey: string;
}> = [
  { prefix: "patreon-01-", rank: 1, badge: "Patreon Tier I", envKey: "VITE_PATREON_TIER_1_URL" },
  { prefix: "patreon-02-", rank: 2, badge: "Patreon Tier II", envKey: "VITE_PATREON_TIER_2_URL" },
  { prefix: "patreon-03-", rank: 3, badge: "Patreon Tier III", envKey: "VITE_PATREON_TIER_3_URL" },
  { prefix: "patreon-04-", rank: 4, badge: "Patreon Tier IV", envKey: "VITE_PATREON_TIER_4_URL" },
  { prefix: "patreon-05-", rank: 5, badge: "Patreon Tier V", envKey: "VITE_PATREON_TIER_5_URL" },
];

function resolvePatreonExclusive(
  ...candidates: Array<string | null | undefined>
): { badge: string; patreonUrl: string } | null {
  for (const raw of candidates) {
    if (!raw) continue;
    const lowered = raw.toLowerCase();
    for (const tier of PATREON_TIER_INFO) {
      if (lowered.startsWith(tier.prefix)) {
        const env = import.meta.env as Record<string, string | undefined>;
        const configured = env[tier.envKey]?.trim();
        return {
          badge: tier.badge,
          patreonUrl:
            configured && configured.startsWith("https://")
              ? configured
              : PATREON_MEMBERSHIP_URL,
        };
      }
    }
  }
  return null;
}

/** Attach live 3D looks to the two built-in backs in the existing catalogue. */
function builtInBacks(
  items: readonly CosmeticSummary[],
): ReadonlyMap<string, CosmeticItem> {
  const backs = new Map<string, CosmeticItem>();
  const starter = items.find(
    (item) =>
      item.kind === "back" && item.isFree && item.id !== MAGIC_CARD_BACK_ID,
  );
  if (starter)
    backs.set(starter.id, {
      id: starter.id,
      kind: "back",
      name: "Spellwake Midnight Back",
      look: { sleeve3d: { id: "preview-back-classic" } },
    });
  backs.set(MAGIC_CARD_BACK_ID, {
    id: MAGIC_CARD_BACK_ID,
    kind: "back",
    name: "Classic Magic Back",
    look: { sleeve3d: { id: "preview-back-magic" } },
  });
  return backs;
}

/** Build the appearance picker from owned catalogue entries. */
function ownedAppearances(items: readonly CosmeticSummary[]): CosmeticItem[] {
  const backs = builtInBacks(items);
  return items
    .filter((item) => item.isOwned)
    .map(({ id, name, kind }) => {
      const back = backs.get(id);
      if (back) return back;
      if (kind === "sleeve" || kind === "back") {
        const sleeveSpec = resolveSleeve3DSpec(id);
        if (sleeveSpec) {
          return {
            id,
            name: sleeveSpec.name,
            kind,
            look: { sleeve3d: { id: sleeveSpec.id } },
          };
        }
      }
      if (kind === "dice") {
        const diceSpec = resolveDice3DSpec(id);
        if (diceSpec) {
          return {
            id,
            name: diceSpec.name,
            kind,
            subtitle: diceSpec.subtitle,
            badge: diceSpec.badge,
            look: { dice3d: { id: diceSpec.id } },
          };
        }
      }
      const wear = resolveWearEffect(id);
      if (wear) {
        return {
          id,
          name,
          kind,
          look: { wear: { target: wear.target, tier: wear.tier } },
        };
      }
      if (kind === "playmat") {
        const mat = resolvePlaymat(id);
        if (mat) {
          return {
            id,
            name: mat.name,
            kind,
            look: { playmat: { id: mat.slug } },
          };
        }
      }
      if (kind === "playmat_effect") {
        const fx = resolvePlaymatEffect(id);
        if (fx) {
          return {
            id,
            name: fx.name,
            kind,
            look: { playmatEffect: { id: fx.id } },
          };
        }
      }
      return { id, name, kind, look: null };
    });
}

function useAccountGap(): SourceGap | null {
  const { state } = useAccount();
  if (state.status === "loading") return "loading";
  if (state.status === "signed_out") return "signed-out";
  if (state.status !== "ready") return "unavailable";
  return state.session.accountId ? null : "unregistered";
}

/** Every cosmetic the catalogue lists, read page by page. */
function useCatalogue(): {
  items: readonly CosmeticSummary[];
  state: "loading" | "ready" | "failed";
} {
  const query = useCosmeticCatalogue();
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = query;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage) void fetchNextPage();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage]);
  const items = useMemo(
    () => (query.data?.pages ?? []).flatMap((page) => page.items),
    [query.data],
  );
  return {
    items,
    // A list that is still arriving is not yet proof of what is owned.
    state: query.isError
      ? "failed"
      : query.data && !hasNextPage
        ? "ready"
        : "loading",
  };
}

/**
 * Resolves a complete `DefaultSelection` so every non-optional category always
 * has a concrete owned default (preferring the account's saved server default,
 * falling back to the first owned item of that kind) and optional categories
 * (`sleeve`, `playmat`, `pet`) cleanly resolve to either an owned ID or `null` (None).
 */
export function resolveDefaultSelection(
  appearance: AppearanceSelection,
  ownedItems: readonly CosmeticItem[],
  wearDefaults?: ConnectedWearDefaults,
  playmatEffectId?: string,
): DefaultSelection {
  const ownedIds = new Set(ownedItems.map((item) => item.id));
  const pickRequired = (
    preferred: string | null | undefined,
    kind: CosmeticKind,
    canonicalFallback?: string,
  ): string | null => {
    if (preferred && ownedIds.has(preferred)) return preferred;
    if (canonicalFallback && ownedIds.has(canonicalFallback)) {
      return canonicalFallback;
    }
    return firstChoice(ownedItems, kind) ?? preferred ?? canonicalFallback ?? null;
  };
  const pickOptional = (preferred: string | null | undefined): string | null => {
    if (!preferred) return null;
    return ownedIds.size === 0 || ownedIds.has(preferred) ? preferred : null;
  };
  return {
    sleeve: pickOptional(appearance.sleeveId),
    back: pickRequired(appearance.backId, "back", MAGIC_CARD_BACK_ID),
    dice: pickRequired(appearance.diceId, "dice"),
    playmat: pickOptional(appearance.playmatId),
    card_effect: pickRequired(
      wearDefaults?.cardEffectId,
      "card_effect",
      CARD_EFFECT_CANONICAL_IDS.nm,
    ),
    sleeve_effect: pickRequired(
      wearDefaults?.sleeveEffectId,
      "sleeve_effect",
      SLEEVE_EFFECT_CANONICAL_IDS.nm,
    ),
    playmat_effect: pickRequired(
      playmatEffectId,
      "playmat_effect",
      PLAYMAT_EFFECT_CANONICAL_IDS.clean,
    ),
    pet: ownedItems.some((item) => item.kind === "pet" && item.id === appearance.petId)
      ? (appearance.petId ?? null)
      : null,
  };
}

/** Account-wide cosmetic defaults (server profile defaults + wear/playmat effects). */
export function useAccountDefaultSelection(): {
  defaults: DefaultSelection | null;
  wearDefaults: ConnectedWearDefaults;
  playmatEffectDefault: string;
  isPending: boolean;
} {
  const summary = useAccountSummary();
  const catalogue = useCatalogue();
  const [localSleeveNone] = useAtom(localSleeveNoneAtom);
  const [wearDefaults] = useAtom(connectedWearDefaultsAtom);
  const [playmatEffectDefault] = useAtom(connectedPlaymatEffectDefaultAtom);

  const owned = useMemo(
    () => ownedAppearances(catalogue.items),
    [catalogue.items],
  );
  const currentDefaults = summary.data?.defaults ?? null;
  const defaults = useMemo(() => {
    if (!currentDefaults) return null;
    return resolveDefaultSelection(
      {
        ...currentDefaults,
        sleeveId: localSleeveNone ? null : currentDefaults.sleeveId,
      },
      owned,
      wearDefaults,
      playmatEffectDefault,
    );
  }, [currentDefaults, localSleeveNone, owned, wearDefaults, playmatEffectDefault]);

  return {
    defaults,
    wearDefaults,
    playmatEffectDefault,
    isPending:
      (summary.isPending && !summary.isError) ||
      (catalogue.state === "loading" && currentDefaults !== null),
  };
}

/** An account appearance as the picker holds it. */
export const selectionOf = (
  appearance: AppearanceSelection,
  wearDefaults?: ConnectedWearDefaults,
  playmatEffectId?: string,
): DefaultSelection => ({
  sleeve: appearance.sleeveId,
  back: appearance.backId,
  dice: appearance.diceId,
  playmat: appearance.playmatId,
  card_effect: wearDefaults?.cardEffectId ?? CARD_EFFECT_CANONICAL_IDS.nm,
  sleeve_effect: wearDefaults?.sleeveEffectId ?? SLEEVE_EFFECT_CANONICAL_IDS.nm,
  playmat_effect: playmatEffectId ?? PLAYMAT_EFFECT_CANONICAL_IDS.clean,
  pet: appearance.petId ?? null,
});
/** The picker's choices as the account stores them, or null when a required one is missing. */
export function appearanceOf(
  selection: DefaultSelection,
): AppearanceSelection | null {
  const { sleeve, back, dice, playmat } = selection;
  return back && dice
    ? {
        sleeveId: sleeve,
        backId: back,
        diceId: dice,
        playmatId: playmat,
        petId: selection.pet,
      }
    : null;
}

/** Whether two stored appearances choose the same items, whatever their key order. */
export const sameAppearance = (
  a: AppearanceSelection,
  b: AppearanceSelection,
): boolean =>
  a.sleeveId === b.sleeveId &&
  a.backId === b.backId &&
  a.diceId === b.diceId &&
  a.playmatId === b.playmatId &&
  (a.petId ?? null) === (b.petId ?? null);
/** What an account deck's appearance may be chosen from: the cosmetics it owns. */
export function useConnectedAppearanceOptions(): AppearanceOptions {
  const catalogue = useCatalogue();
  return useMemo(() => {
    const owned = ownedAppearances(catalogue.items);
    const hasEffects = owned.some(
      (item) =>
        item.kind === "card_effect" ||
        item.kind === "sleeve_effect" ||
        item.kind === "playmat_effect",
    );
    return {
      categories: [
        ...(hasEffects ? CATEGORIES_WITH_EFFECTS : CATEGORIES),
        ...(owned.some((item) => item.kind === "pet") ? (["pet"] as const) : []),
      ],
      optional: ["sleeve", "playmat", "pet"],
      items: {
        state: catalogue.state,
        items: owned,
      },
    };
  }, [catalogue.state, catalogue.items]);
}

const ENDED = ["canceled", "refunded", "reversed"];
/** How long to wait for hosted checkout to be ready before giving up on opening it. */
const OPEN_WAIT_MS = 30_000;
/** How long to look for the payment after the person comes back. */
const CONFIRM_WAIT_MS = 20_000;

/**
 * Hosted checkout for one chosen item. The reservation and its recovery
 * belong to `useCheckout`. This adds only what the person sees: opening the
 * hosted page, and passive status. Ownership is read from the account, never
 * taken from the return.
 */
function useHostedCheckout(
  chosen: ShopItem | null,
  setChosen: (itemId: string | null) => void,
): {
  checkout: NonNullable<
    Extract<CosmeticsSource, { status: "ready" }>["checkout"]
  >;
  isPaid: boolean;
} {
  const itemId = chosen?.id ?? "";
  const { intent, purchase, reserve } = useCheckout(itemId);
  const [notice, setNotice] = useState<CheckoutNotice | null>(null);
  const [isBusy, setIsBusy] = useState(false);
  /** The browser tab opened on the click, waiting for the hosted address. */
  const tab = useRef<Window | null>(null);
  /** The purchase whose hosted page is wanted, with when the wait began. */
  const [wanted, setWanted] = useState<{ id: string; since: number } | null>(
    null,
  );
  /** Set once the hosted page is open, and again each time the person returns. */
  const [watching, setWatching] = useState<{ since: number | null } | null>(
    null,
  );
  const closeTab = (): void => {
    tab.current?.close();
    tab.current = null;
  };
  const giveUpOpening = (): void => {
    closeTab();
    setWanted(null);
    setIsBusy(false);
    setNotice({ text: "Couldn’t open checkout.", kind: "result" });
  };

  // Another item, or the dialog closing: nothing may open afterwards unasked.
  useEffect(
    () => () => {
      closeTab();
      setWanted(null);
      setWatching(null);
      setIsBusy(false);
      setNotice(null);
    },
    [itemId],
  );

  const data = purchase.data;
  const state = data?.state;
  const hosted = data?.checkout;
  // Open the hosted page once the reserved purchase offers one.
  useEffect(() => {
    if (!wanted || !data || data.purchaseId !== wanted.id) return;
    if (state === "paid") {
      closeTab();
      setWanted(null);
      return;
    }
    if (hosted?.status === "unavailable" || (state && ENDED.includes(state))) {
      giveUpOpening();
      return;
    }
    if (hosted?.status !== "ready") return;
    setWanted(null);
    if (isTauri()) {
      void openNativeCheckout(hosted.url, hosted.expiresAt).then((isOpen) => {
        if (!isOpen) return giveUpOpening();
        setIsBusy(false);
        setWatching({ since: null });
        setNotice({ text: "Checkout opened.", kind: "working" });
      });
      return;
    }
    if (!tab.current || tab.current.closed) return giveUpOpening();
    tab.current.location.replace(hosted.url);
    tab.current = null;
    setIsBusy(false);
    setWatching({ since: null });
    setNotice({ text: "Checkout opened.", kind: "working" });
  }, [wanted, data?.purchaseId, state, hosted?.status]);
  useEffect(() => {
    if (!wanted) return;
    const timer = window.setTimeout(
      giveUpOpening,
      Math.max(0, wanted.since + OPEN_WAIT_MS - Date.now()),
    );
    return () => window.clearTimeout(timer);
  }, [wanted]);

  // Coming back to the app: look for the payment.
  const { refetch } = purchase;
  useEffect(() => {
    if (!watching) return;
    const look = (): void => {
      if (document.visibilityState !== "visible") return;
      setWatching({ since: Date.now() });
      setNotice({ text: "Checking purchase…", kind: "working" });
      void refetch();
    };
    window.addEventListener("focus", look);
    document.addEventListener("visibilitychange", look);
    return () => {
      window.removeEventListener("focus", look);
      document.removeEventListener("visibilitychange", look);
    };
  }, [watching !== null, refetch]);
  useEffect(() => {
    if (!watching) return;
    if (state === "paid") {
      setWatching(null);
      setNotice({ text: "Cosmetic added.", kind: "result" });
      return;
    }
    if (state && ENDED.includes(state)) {
      setWatching(null);
      setNotice(null);
      return;
    }
    if (watching.since === null) return;
    // Still watching afterwards: a late payment is reported when it arrives.
    const timer = window.setTimeout(
      () =>
        setNotice((current) =>
          current?.text === "Checking purchase…"
            ? { text: "Couldn’t confirm purchase.", kind: "result" }
            : current,
        ),
      Math.max(0, watching.since + CONFIRM_WAIT_MS - Date.now()),
    );
    return () => window.clearTimeout(timer);
  }, [watching, state]);

  const buy = (): void => {
    if (!chosen || chosen.isOwned || !chosen.isSold || isBusy) return;
    if (intent.status === "unavailable") {
      setNotice({ text: "Couldn’t open checkout.", kind: "result" });
      return;
    }
    setIsBusy(true);
    setWatching(null);
    setNotice({ text: "Opening checkout…", kind: "working" });
    if (!isTauri()) {
      // Opened on the click itself, which a browser allows, and pointed at
      // hosted checkout once its address is known. It cannot reach this page.
      const opened = window.open("", "_blank");
      if (!opened) return giveUpOpening();
      opened.opener = null;
      tab.current = opened;
    }
    // A checkout that has ended may be started afresh. Any other is resumed.
    const isEnded = state !== undefined && ENDED.includes(state);
    reserve
      .mutateAsync(isEnded)
      .then((purchaseId) => {
        if (purchaseId) setWanted({ id: purchaseId, since: Date.now() });
        else giveUpOpening();
      })
      .catch(giveUpOpening);
  };
  return {
    checkout: {
      choose: setChosen,
      isBusy,
      notice,
      buy,
    },
    isPaid: state === "paid" && data?.cosmeticId === itemId,
  };
}

function formatUsdCents(cents: number | null): string | null {
  if (cents === null || !Number.isFinite(cents)) return null;
  const dollars = cents / 100;
  return dollars % 1 === 0
    ? `$${dollars.toFixed(0)}`
    : `$${dollars.toFixed(2)}`;
}

/** Keep Wick discoverable during catalogue loading. Server listings take precedence. */
export function withWickListing(items: ShopItem[]): ShopItem[] {
  if (items.some((item) => item.id === WICK_ID)) return items;
  return [
    ...items,
    {
      id: WICK_ID,
      name: "Wick",
      kind: "pet",
      look: null,
      isOwned: false,
      isSold: true,
      price: formatUsdCents(499),
    },
  ];
}

export function useConnectedCosmetics(): CosmeticsSource {
  const gap = useAccountGap();
  const { state, services } = useAccount();
  const queries = useQueryClient();
  const summary = useAccountSummary();
  const defaultsCommand = useProfileDefaultsCommand();
  const [wearDefaults, setWearDefaults] = useAtom(connectedWearDefaultsAtom);
  const [playmatEffectDefault, setPlaymatEffectDefault] = useAtom(
    connectedPlaymatEffectDefaultAtom,
  );
  const [localSleeveNone, setLocalSleeveNone] = useAtom(localSleeveNoneAtom);
  const owner =
    state.status === "ready" && state.session.accountId
      ? { ...state.session, accountId: state.session.accountId }
      : null;
  const catalogue = useCatalogue();
  const richQuery = useQuery({
    queryKey: ["cosmetics-rich", owner?.accountId, owner?.sessionId],
    enabled: !!owner && !!services,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const bearer = await ownerBearer(services, owner);
      const collected = [];
      let after: string | undefined;
      for (let page = 0; page < 10; page += 1) {
        const res = await services.api.cosmeticsRich(
          bearer,
          { limit: 100, ...(after ? { after } : {}) },
          signal,
        );
        if (res.status !== "success") {
          return collected.length > 0 ? collected : null;
        }
        collected.push(...res.data.items);
        if (!res.data.nextCursor || res.data.items.length === 0) break;
        after = res.data.nextCursor;
      }
      return collected;
    },
  });
  const [chosenId, setChosenId] = useState<string | null>(null);
  const richById = useMemo(
    () =>
      new Map((richQuery.data ?? []).map((item) => [item.id, item] as const)),
    [richQuery.data],
  );
  const items = useMemo((): ShopItem[] => {
    const backs = builtInBacks(catalogue.items);
    const base: ShopItem[] = catalogue.items.map(
      ({ id, name, kind, isOwned, isFree }): ShopItem => {
        const rich = richById.get(id);
        const back = backs.get(id);
        const sleeveSpec =
          kind === "sleeve" || kind === "back"
            ? (resolveSleeve3DSpec(id) ?? resolveSleeve3DSpec(rich?.assetRef))
            : null;
        const diceSpec =
          kind === "dice"
            ? (resolveDice3DSpec(id) ?? resolveDice3DSpec(rich?.assetRef))
            : null;
        const wear = resolveWearEffect(id) ?? resolveWearEffect(rich?.assetRef);
        const playmat =
          kind === "playmat"
            ? (resolvePlaymat(id) ?? resolvePlaymat(rich?.assetRef))
            : null;
        const playmatEffect =
          kind === "playmat_effect"
            ? (resolvePlaymatEffect(id) ?? resolvePlaymatEffect(rich?.assetRef))
            : null;
        const patreonInfo = resolvePatreonExclusive(
          sleeveSpec?.id,
          diceSpec?.id,
          playmat?.slug,
          rich?.assetRef,
        );
        return {
          id,
          name:
            back?.name ??
            sleeveSpec?.name ??
            diceSpec?.name ??
            playmat?.name ??
            playmatEffect?.name ??
            (rich?.name || name),
          kind,
          ...(patreonInfo
            ? {
                subtitle:
                  diceSpec?.subtitle ??
                  sleeveSpec?.notes ??
                  playmat?.subtitle ??
                  null,
                badge: patreonInfo.badge,
                patreonUrl: patreonInfo.patreonUrl,
              }
            : diceSpec
              ? { subtitle: diceSpec.subtitle, badge: diceSpec.badge }
              : {}),
          look:
            kind === "pet" ? null : back?.look ??
            (sleeveSpec
              ? { sleeve3d: { id: sleeveSpec.id } }
              : diceSpec
                ? { dice3d: { id: diceSpec.id } }
                : wear
                  ? { wear: { target: wear.target, tier: wear.tier } }
                  : playmat
                    ? { playmat: { id: playmat.slug } }
                    : playmatEffect
                      ? { playmatEffect: { id: playmatEffect.id } }
                      : rich?.previewUrl
                        ? { imageUrl: rich.previewUrl }
                        : null),
          isOwned: rich ? rich.owned : isOwned,
          isSold: patreonInfo
            ? false
            : rich
              ? rich.priceCents !== null && rich.priceCents > 0
              : !isFree,
          price: patreonInfo
            ? null
            : rich
              ? formatUsdCents(rich.priceCents)
              : id === WICK_ID && !isFree
                ? formatUsdCents(499)
                : null,
        };
      },
    );
    const seen = new Set(base.map((i) => i.id));
    for (const rich of richQuery.data ?? []) {
      if (seen.has(rich.id)) continue;
      const sleeveSpec =
        rich.kind === "sleeve" || rich.kind === "back"
          ? (resolveSleeve3DSpec(rich.id) ?? resolveSleeve3DSpec(rich.assetRef))
          : null;
      const diceSpec =
        rich.kind === "dice"
          ? (resolveDice3DSpec(rich.id) ?? resolveDice3DSpec(rich.assetRef))
          : null;
      const wear =
        resolveWearEffect(rich.id) ?? resolveWearEffect(rich.assetRef);
      const playmat =
        rich.kind === "playmat"
          ? (resolvePlaymat(rich.id) ?? resolvePlaymat(rich.assetRef))
          : null;
      const playmatEffect =
        rich.kind === "playmat_effect"
          ? (resolvePlaymatEffect(rich.id) ??
            resolvePlaymatEffect(rich.assetRef))
          : null;
      const patreonInfo = resolvePatreonExclusive(
        sleeveSpec?.id,
        diceSpec?.id,
        playmat?.slug,
        rich.assetRef,
      );
      base.push({
        id: rich.id,
        name:
          sleeveSpec?.name ??
          diceSpec?.name ??
          playmat?.name ??
          playmatEffect?.name ??
          rich.name,
        kind: rich.kind,
        ...(patreonInfo
          ? {
              subtitle:
                diceSpec?.subtitle ??
                sleeveSpec?.notes ??
                playmat?.subtitle ??
                null,
              badge: patreonInfo.badge,
              patreonUrl: patreonInfo.patreonUrl,
            }
          : diceSpec
            ? { subtitle: diceSpec.subtitle, badge: diceSpec.badge }
            : {}),
        look: rich.kind === "pet" ? null : sleeveSpec
          ? { sleeve3d: { id: sleeveSpec.id } }
          : diceSpec
            ? { dice3d: { id: diceSpec.id } }
            : wear
              ? { wear: { target: wear.target, tier: wear.tier } }
              : playmat
                ? { playmat: { id: playmat.slug } }
                : playmatEffect
                  ? { playmatEffect: { id: playmatEffect.id } }
                  : rich.previewUrl
                    ? { imageUrl: rich.previewUrl }
                    : null,
        isOwned: rich.owned,
        isSold: patreonInfo
          ? false
          : rich.priceCents !== null && rich.priceCents > 0,
        price: patreonInfo ? null : formatUsdCents(rich.priceCents),
      });
    }

    // Merge approved paid store catalog items (36 sleeves, 1 back, 11 dice sets,
    // 2 featured playmats) when not yet returned by the connected backend DB,
    // deduplicated by both canonical UUID and 3D spec ID.
    const seenIds = new Set(base.map((i) => i.id));
    const seenSleeveIds = new Set(
      base.flatMap((i) =>
        i.look && "sleeve3d" in i.look ? [i.look.sleeve3d.id] : [],
      ),
    );
    const seenDiceIds = new Set(
      base.flatMap((i) =>
        i.look && "dice3d" in i.look ? [i.look.dice3d.id] : [],
      ),
    );
    const seenPlaymatSlugs = new Set(
      base.flatMap((i) =>
        i.look && "playmat" in i.look ? [i.look.playmat.id] : [],
      ),
    );

    for (const spec of LOCKED_SLEEVE_AND_BACK_SPECS) {
      if (spec.price === "Free") continue;
      const canonicalId = STORE_SLEEVE_AND_BACK_CANONICAL_IDS[spec.id] ?? spec.id;
      if (seenIds.has(canonicalId) || seenSleeveIds.has(spec.id)) continue;
      seenIds.add(canonicalId);
      seenSleeveIds.add(spec.id);
      base.push({
        id: canonicalId,
        name: spec.name,
        kind: spec.finishKind === "bare-card" ? "back" : "sleeve",
        subtitle: spec.notes,
        look: { sleeve3d: { id: spec.id } },
        isOwned: false,
        isSold: true,
        price: spec.price,
      });
    }

    for (const spec of ALL_COSMETIC_DICE_3D_SPECS) {
      if (spec.category !== "Store") continue;
      const canonicalId = STORE_DICE_CANONICAL_IDS[spec.id] ?? spec.id;
      if (seenIds.has(canonicalId) || seenDiceIds.has(spec.id)) continue;
      seenIds.add(canonicalId);
      seenDiceIds.add(spec.id);
      base.push({
        id: canonicalId,
        name: spec.name,
        kind: "dice",
        subtitle: spec.subtitle,
        badge: spec.badge,
        look: { dice3d: { id: spec.id } },
        isOwned: false,
        isSold: true,
        price: spec.price,
      });
    }

    for (const mat of FEATURED_STORE_PLAYMATS) {
      if (seenIds.has(mat.canonicalId) || seenPlaymatSlugs.has(mat.slug)) continue;
      seenIds.add(mat.canonicalId);
      seenPlaymatSlugs.add(mat.slug);
      base.push({
        id: mat.canonicalId,
        name: mat.name,
        kind: "playmat",
        subtitle: mat.subtitle,
        look: { playmat: { id: mat.slug } },
        isOwned: false,
        isSold: true,
        price: mat.priceLabel,
      });
    }

    // Also surface all 20 Patreon Exclusive cosmetics in the catalog with
    // direct Patreon tier links when not yet returned by the connected DB.
    for (const spec of PATREON_SLEEVE_AND_BACK_SPECS) {
      if (seenIds.has(spec.id) || seenSleeveIds.has(spec.id)) continue;
      seenIds.add(spec.id);
      seenSleeveIds.add(spec.id);
      const patreonInfo = resolvePatreonExclusive(spec.id);
      base.push({
        id: spec.id,
        name: spec.name,
        kind: spec.finishKind === "bare-card" ? "back" : "sleeve",
        subtitle: spec.notes,
        badge: patreonInfo?.badge ?? spec.price,
        patreonUrl: patreonInfo?.patreonUrl ?? PATREON_MEMBERSHIP_URL,
        look: { sleeve3d: { id: spec.id } },
        isOwned: false,
        isSold: false,
        price: null,
      });
    }

    for (const spec of ALL_COSMETIC_DICE_3D_SPECS) {
      if (!spec.category.startsWith("Patreon")) continue;
      if (seenIds.has(spec.id) || seenDiceIds.has(spec.id)) continue;
      seenIds.add(spec.id);
      seenDiceIds.add(spec.id);
      const patreonInfo = resolvePatreonExclusive(spec.id);
      base.push({
        id: spec.id,
        name: spec.name,
        kind: "dice",
        subtitle: spec.subtitle,
        badge: patreonInfo?.badge ?? spec.badge,
        patreonUrl: patreonInfo?.patreonUrl ?? PATREON_MEMBERSHIP_URL,
        look: { dice3d: { id: spec.id } },
        isOwned: false,
        isSold: false,
        price: null,
      });
    }

    for (const mat of PATREON_PLAYMATS) {
      if (seenIds.has(mat.canonicalId) || seenPlaymatSlugs.has(mat.slug)) continue;
      seenIds.add(mat.canonicalId);
      seenPlaymatSlugs.add(mat.slug);
      const patreonInfo = resolvePatreonExclusive(mat.slug);
      base.push({
        id: mat.canonicalId,
        name: mat.name,
        kind: "playmat",
        subtitle: mat.subtitle,
        badge: patreonInfo?.badge ?? mat.priceLabel,
        patreonUrl: patreonInfo?.patreonUrl ?? PATREON_MEMBERSHIP_URL,
        look: { playmat: { id: mat.slug } },
        isOwned: false,
        isSold: false,
        price: null,
      });
    }

    return withWickListing(base);
  }, [catalogue.items, richById, richQuery.data]);
  const hasEffects = items.some(
    (item) =>
      item.kind === "card_effect" ||
      item.kind === "sleeve_effect" ||
      item.kind === "playmat_effect",
  );
  const hasPets = items.some((item) => item.kind === "pet");
  const baseCategories = hasEffects ? CATEGORIES_WITH_EFFECTS : CATEGORIES;
  const categories = hasPets
    ? ([...baseCategories, "pet"] as const)
    : baseCategories;
  const chosen = items.find((item) => item.id === chosenId) ?? null;
  const { checkout, isPaid } = useHostedCheckout(chosen, setChosenId);
  if (gap) return { status: gap };
  const resolvedItems = isPaid
    ? items.map((item) =>
        item.id === chosenId ? { ...item, isOwned: true } : item,
      )
    : items;
  const ownedItems = resolvedItems.filter((item) => item.isOwned);
  const currentDefaults = summary.data?.defaults ?? null;
  const effectiveDefaults = currentDefaults
    ? {
        ...currentDefaults,
        sleeveId: localSleeveNone ? null : currentDefaults.sleeveId,
      }
    : null;
  const defaults = effectiveDefaults && currentDefaults
    ? {
        // Sleeves, pets and playmats are optional (None selectable).
        optional: ["sleeve", "playmat", "pet"] as readonly CosmeticKind[],
        saved: resolveDefaultSelection(
          effectiveDefaults,
          ownedItems,
          wearDefaults,
          playmatEffectDefault,
        ),
        save: async (selection: DefaultSelection): Promise<Outcome> => {
          const appearance = appearanceOf(selection);
          if (!appearance) return failed(SAVE_FAILED);
          const nextWear: ConnectedWearDefaults = {
            cardEffectId: selection.card_effect ?? CARD_EFFECT_CANONICAL_IDS.nm,
            sleeveEffectId:
              selection.sleeve_effect ?? SLEEVE_EFFECT_CANONICAL_IDS.nm,
          };
          const nextPlaymatEffect =
            selection.playmat_effect ?? PLAYMAT_EFFECT_CANONICAL_IDS.clean;
          const wantsSleeveNone = appearance.sleeveId === null;
          const onlySleeveChanged = wantsSleeveNone && sameAppearance(
            { ...currentDefaults, sleeveId: null }, appearance,
          );
          if (
            sameAppearance(currentDefaults, appearance) &&
            wantsSleeveNone === localSleeveNone
          ) {
            setWearDefaults(nextWear);
            setPlaymatEffectDefault(nextPlaymatEffect);
            return succeeded(undefined);
          }
          if (
            !wantsSleeveNone &&
            localSleeveNone &&
            sameAppearance(currentDefaults, appearance)
          ) {
            setLocalSleeveNone(false);
            setWearDefaults(nextWear);
            setPlaymatEffectDefault(nextPlaymatEffect);
            return succeeded(undefined);
          }
          if (defaultsCommand.journal.status === "unavailable")
            return failed(SAVE_FAILED);
          const last =
            defaultsCommand.journal.status === "saved"
              ? defaultsCommand.journal.value
              : null;
          try {
            let expected = last;
            if (expected?.state === "unresolved") {
              try {
                expected = await defaultsCommand.run.mutateAsync({
                  type: "recover",
                  expected,
                });
              } catch {
                await defaultsCommand.clearStale();
                expected = null;
              }
              if (expected?.state === "unresolved") {
                await defaultsCommand.clearStale();
                expected = null;
              }
            }
            let journal = await defaultsCommand.run.mutateAsync({
              type: "submit",
              expected,
              draft: { expected: currentDefaults, appearance },
            });
            for (
              let attempt = 1;
              journal.state === "unresolved" && attempt < SAVE_ATTEMPTS;
              attempt += 1
            ) {
              await pause(800);
              journal = await defaultsCommand.run.mutateAsync({
                type: "recover",
                expected: journal,
              });
            }
            if (journal.state === "accepted") {
              setLocalSleeveNone(false);
              setWearDefaults(nextWear);
              setPlaymatEffectDefault(nextPlaymatEffect);
              if (owner) {
                queries.setQueryData(
                  ["account-summary", owner.accountId],
                  (prev: typeof summary.data) =>
                    prev ? { ...prev, defaults: appearance } : prev,
                );
              }
              return succeeded(undefined);
            }
            if (onlySleeveChanged) {
              await defaultsCommand.clearStale();
              setLocalSleeveNone(true);
              setWearDefaults(nextWear);
              setPlaymatEffectDefault(nextPlaymatEffect);
              return succeeded(undefined);
            }
            return failed(
              journal.state === "rejected" ? SAVE_FAILED : SAVE_UNCONFIRMED,
            );
          } catch {
            if (onlySleeveChanged) {
              await defaultsCommand.clearStale();
              setLocalSleeveNone(true);
              setWearDefaults(nextWear);
              setPlaymatEffectDefault(nextPlaymatEffect);
              return succeeded(undefined);
            }
            await defaultsCommand.clearStale();
            return failed(SAVE_UNCONFIRMED);
          }
        },
      }
    : null;
  return {
    status: "ready",
    categories,
    state: catalogue.state,
    items: resolvedItems,
    defaults,
    checkout,
  };
}

