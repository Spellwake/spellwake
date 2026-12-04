import { useEffect, useMemo, useRef, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAtom } from "jotai";
import {
  identifierSchema,
  type CardMetadata,
  type DeckDetail,
} from "@spellwake/application-contracts";
import type { ManaColor } from "@spellwake/deck-box";
import { accountLastFormatAtoms } from "../atoms/deck-shelf";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer, useDeckLibrary } from "../data/account";
import { cardKey, type BuilderCard } from "../data/builder-catalogue";
import {
  builderCardFromMetadata,
  lookupFormatLegality,
  matchesBuilderColorFilter,
  matchesBuilderTypeFilter,
  parseCardCharacteristics,
} from "../data/card-metadata-adapter";
import {
  acquireCustomArtUrl,
  releaseCustomArtUrl,
} from "../data/custom-art-cache";
import { toArtCropUrl } from "../data/scryfall-images";
import { isCommanderFormatLabel } from "../data/commander-brackets";
import { formatRulesFor, isCardLegalInFormat } from "../data/deck-rules";
import { useDeckImportCommand } from "../data/deck-import-command";
import { importEntries } from "../data/deck-import-flow";
import { useCardSearch, useDeckLabels } from "../data/catalogue";
import {
  useDeckCommand,
  useDeckFormats,
  useOwnedDeck,
} from "../data/deck-commands";
import {
  appearanceOf,
  sameAppearance,
  selectionOf,
  useConnectedAppearanceOptions,
} from "../cosmetics/connected-cosmetics";
import {
  entriesFrom,
  linesFrom,
  printingLabel,
  refusalMessage,
  sameCustomEntries,
  sameEntries,
  settingsOf,
} from "./connected-mapping";
import {
  failed,
  succeeded,
  type DeckBuilderSource,
  type DeckShelfSource,
  type FormatChoice,
  type Outcome,
  type PlayMode,
  type SourceGap,
} from "./deck-sources";

/**
 * The signed-in account's decks, through the application API. These hooks
 * only compose the existing reads and journaled commands. They add no request
 * of their own, and they offer nothing the server has no command for.
 */
type Command = ReturnType<typeof useDeckCommand>;
type CommandDraft = Extract<
  Parameters<Command["run"]["mutateAsync"]>[0],
  { type: "submit" }
>["draft"];
/** The box shown for an account deck. Chosen cosmetics do not map to box art yet. */

const SEARCH_PAUSE_MS = 180;
const MIN_SEARCH_CHARS = 2;
const IMPORT_FAILED = "Couldn’t import deck.";
const IMPORT_UNCONFIRMED = "Couldn’t confirm import.";
/** Total tries at settling one import, the first included. */
const IMPORT_ATTEMPTS = 3;
const pause = (ms: number): Promise<void> =>
  new Promise((resolve) => window.setTimeout(resolve, ms));

const WUBRG_ORDER: readonly ManaColor[] = ["W", "U", "B", "R", "G"];

/** Why the account has nothing to show, or null when it can be read. */
function useAccountGap(): SourceGap | null {
  const { state } = useAccount();
  if (state.status === "loading") return "loading";
  if (state.status === "signed_out") return "signed-out";
  if (state.status !== "ready") return "unavailable";
  return state.session.accountId ? null : "unregistered";
}

/**
 * Sends one command through its journal. An earlier attempt that never got an
 * answer is settled first and reported, never silently replaced.
 */
async function submit(
  command: Command,
  draft: CommandDraft,
): Promise<Outcome<string>> {
  // The journal is the durable record of the last attempt. Without it a retry could repeat a save.
  if (command.journal.status === "unavailable")
    return failed("This device can’t keep a record of the save. Retry later.");
  const last =
    command.journal.status === "saved" ? command.journal.value : null;
  const waiting = last?.state === "unresolved" ? last : null;
  try {
    const journal = await command.run.mutateAsync(
      waiting
        ? { type: "recover", expected: waiting }
        : { type: "submit", expected: last, draft },
    );
    if (waiting)
      return failed(
        "An earlier save just finished. Check the deck, then retry.",
      );
    if (journal.state === "accepted") return succeeded(journal.ack.resourceId);
    return failed(
      journal.state === "rejected"
        ? refusalMessage(journal.errors)
        : "The save is not confirmed yet. Retry.",
    );
  } catch (error) {
    return failed(
      error instanceof Error ? error.message : "Couldn’t reach the server.",
    );
  }
}

/** Every format, read page by page. The list is short and the screen filters by it. */
function useFormats(): {
  formats: readonly FormatChoice[];
  gap: SourceGap | null;
} {
  const query = useDeckFormats();
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = query;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage) void fetchNextPage();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage]);
  const formats = useMemo(
    () =>
      (query.data?.pages ?? [])
        .flatMap((page) => page.items.map(({ id, name }) => ({ id, name })))
        .sort((a, b) => a.name.localeCompare(b.name)),
    [query.data],
  );
  return {
    formats,
    gap: query.isError
      ? "unavailable"
      : query.isPending || hasNextPage
        ? "loading"
        : null,
  };
}

export function useConnectedDeckShelf(mode: PlayMode): DeckShelfSource {
  const accountGap = useAccountGap();
  const library = useDeckLibrary();
  const { formats, gap: formatGap } = useFormats();
  const create = useDeckCommand({ kind: "create" });
  const importCommand = useDeckImportCommand();
  const { state, services } = useAccount();
  const [lastFormatId, rememberFormat] = useAtom(accountLastFormatAtoms[mode]);
  // Search and the format filter work on the whole shelf, so the whole shelf is read.
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = library;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage) void fetchNextPage();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage]);
  const modeDecks = useMemo(
    () =>
      (library.data?.pages ?? [])
        .flatMap((page) => page.items)
        .filter((deck) => deck.mode === mode),
    [library.data, mode],
  );
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const deckIdentityKey = useMemo(
    () =>
      modeDecks
        .map((d) => `${d.id}:${d.currentRevisionId ?? "none"}`)
        .join(","),
    [modeDecks],
  );
  const deckColors = useQuery({
    queryKey: [
      "deck-shelf-color-identities",
      owner?.accountId,
      owner?.sessionId,
      mode,
      deckIdentityKey,
    ],
    enabled: Boolean(owner && services && modeDecks.length > 0),
    staleTime: 5 * 60_000,
    retry: 0,
    queryFn: async ({ signal }): Promise<ReadonlyMap<string, readonly ManaColor[]>> => {
      if (!owner || !services || modeDecks.length === 0) return new Map();
      const bearer = await ownerBearer(services, owner);
      const details = await Promise.all(
        modeDecks.map(async (d) => {
          const res = await services.api.deck(bearer, d.id, signal);
          return res.status === "success" ? res.data : null;
        }),
      );
      const allDefIds = new Set<string>();
      for (const detail of details) {
        for (const entry of detail?.revision?.entries ?? []) {
          if (entry.section !== "considering") {
            allDefIds.add(entry.definitionId);
          }
        }
      }
      const identityByDefId = new Map<string, readonly string[]>();
      const defList = [...allDefIds];
      for (let at = 0; at < defList.length; at += 100) {
        const res = await services.api.cardMetadata(
          bearer,
          { definitionIds: defList.slice(at, at + 100) },
          signal,
        );
        if (res.status !== "success") continue;
        for (const meta of res.data.definitions) {
          const chars = parseCardCharacteristics(meta);
          const derived = new Set<string>(
            (chars.colorIdentity ?? chars.colors ?? []).map((c) =>
              c.toUpperCase(),
            ),
          );
          // Also inspect non-reminder oracle text mana pips and basic land subtypes for full Commander color identity (CR 903.4c).
          if (chars.rulesText) {
            const withoutReminder = chars.rulesText.replace(/\([^)]*\)/g, "");
            for (const match of withoutReminder.matchAll(/\{([^}]+)\}/g)) {
              const sym = (match[1] ?? "").toUpperCase();
              for (const color of WUBRG_ORDER) {
                if (sym.includes(color)) derived.add(color);
              }
            }
          }
          if (chars.typeLine) {
            const sub = chars.typeLine.split(" — ")[1] ?? "";
            if (/\bPlains\b/.test(sub)) derived.add("W");
            if (/\bIsland\b/.test(sub)) derived.add("U");
            if (/\bSwamp\b/.test(sub)) derived.add("B");
            if (/\bMountain\b/.test(sub)) derived.add("R");
            if (/\bForest\b/.test(sub)) derived.add("G");
          }
          identityByDefId.set(meta.definitionId, [...derived]);
        }
      }
      const result = new Map<string, readonly ManaColor[]>();
      for (const detail of details) {
        if (!detail) continue;
        const found = new Set<string>();
        for (const entry of detail.revision?.entries ?? []) {
          if (entry.section === "considering") continue;
          for (const color of identityByDefId.get(entry.definitionId) ?? []) {
            found.add(color.toUpperCase());
          }
        }
        result.set(
          detail.deck.id,
          WUBRG_ORDER.filter((c) => found.has(c)),
        );
      }
      return result;
    },
  });
  const decks = useMemo(
    () =>
      modeDecks.map((deck) => ({
        id: deck.id,
        name: deck.name,
        format: { id: deck.format.id, name: deck.format.name },
        // Deck colors are inferred from the union of card commander color identities (WUBRG order).
        appearance: {
          colors: deckColors.data?.get(deck.id) ?? [],
          faceArt:
            deck.faceCard?.kind === "official"
              ? toArtCropUrl(deck.faceCard.artUrl)
              : null,
        },
      })),
    [modeDecks, deckColors.data],
  );
  if (accountGap) return { status: accountGap };
  if (library.isError) return { status: "unavailable" };
  if (library.isPending || hasNextPage || (modeDecks.length > 0 && deckColors.isPending)) {
    return { status: "loading" };
  }
  if (formatGap) return { status: formatGap };
  return {
    status: "ready",
    decks,
    formats,
    lastFormatId,
    rememberFormat,
    createDeck: async (formatId) => {
      const result = await submit(create, {
        kind: "create",
        command: { name: "Untitled", mode, formatId },
      });
      return result.status === "success"
        ? succeeded({ deckId: result.value })
        : result;
    },
    importDeck: async (formatId, text, name) => {
      const owner =
        state.status === "ready" && state.session.accountId
          ? state.session
          : null;
      if (!owner || !services) return failed(IMPORT_FAILED);
      // Without its record, a retry could make the deck twice.
      if (importCommand.journal.status === "unavailable")
        return failed(IMPORT_FAILED);
      const last =
        importCommand.journal.status === "saved"
          ? importCommand.journal.value
          : null;
      let expected = last;
      try {
        if (last?.state === "unresolved") {
          // An earlier import never got its answer. It is settled before
          // anything else is sent, and opened if it did land.
          const settled = await importCommand.run.mutateAsync({
            type: "recover",
            expected: last,
          });
          if (settled.state === "accepted")
            return succeeded({ deckId: settled.ack.resourceId });
          if (settled.state === "unresolved") return failed(IMPORT_UNCONFIRMED);
          expected = settled;
        }
        const bearer = await ownerBearer(services, owner);
        const found = await importEntries(services.api, bearer, text, () =>
          pause(600),
        );
        if (found.status !== "found") return failed(IMPORT_FAILED);
        const deckName = name?.trim().slice(0, 120) || "Untitled";
        let journal = await importCommand.run.mutateAsync({
          type: "submit",
          expected,
          draft: { name: deckName, mode, formatId, entries: found.entries },
        });
        for (
          let attempt = 1;
          journal.state === "unresolved" && attempt < IMPORT_ATTEMPTS;
          attempt += 1
        ) {
          await pause(800);
          journal = await importCommand.run.mutateAsync({
            type: "recover",
            expected: journal,
          });
        }
        if (journal.state === "accepted")
          return succeeded({
            deckId: journal.ack.resourceId,
            ...(found.importedCount !== undefined
              ? { importedCount: found.importedCount }
              : {}),
            ...(found.totalCount !== undefined
              ? { totalCount: found.totalCount }
              : {}),
            ...(found.missingCount !== undefined
              ? { missingCount: found.missingCount }
              : {}),
          });
        return failed(
          journal.state === "rejected" ? IMPORT_FAILED : IMPORT_UNCONFIRMED,
        );
      } catch {
        // No answer is not a refusal: the deck may have been made.
        return failed(IMPORT_UNCONFIRMED);
      }
    },
    resolveDeckLink: async (url) => {
      const owner =
        state.status === "ready" && state.session.accountId
          ? state.session
          : null;
      if (!owner || !services) {
        return failed("Couldn’t open link. Paste or upload a list.");
      }
      try {
        const bearer = await ownerBearer(services, owner);
        const res = await services.api.resolveDeckLink(bearer, url);
        if (res.status === "success") {
          return succeeded({ name: res.data.name, text: res.data.text });
        }
        if (res.status === "fail") {
          if (res.data.url === "not_found") {
            return failed(
              "Deck not found or private. Check the link or paste a list.",
            );
          }
          if (res.data.url === "unsupported") {
            return failed("Use a Moxfield or Archidekt deck link.");
          }
          if (res.data.url === "too_large") {
            return failed("Deck is too large to import.");
          }
        }
        return failed("Couldn’t open link. Paste or upload a list.");
      } catch {
        return failed("Couldn’t open link. Paste or upload a list.");
      }
    },
  };
}

export function useConnectedDeckBuilder(
  deckId: string | undefined,
): DeckBuilderSource {
  const id = deckId ?? "";
  const isNewDraft = id === "new";
  const isValidId = identifierSchema.safeParse(id).success;
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const draftMode: PlayMode =
    searchParams.get("mode") === "open" ? "open" : "collection";
  const requestedFormatId = searchParams.get("format");
  const accountGap = useAccountGap();
  const { state: accountState, services } = useAccount();
  const queries = useQueryClient();
  const appearanceOptions = useConnectedAppearanceOptions();
  const owned = useOwnedDeck(isValidId ? id : "");
  const { formats, gap: formatGap } = useFormats();
  const createDraftDeck = useDeckCommand({ kind: "create" });
  const changeSettings = useDeckCommand({ kind: "settings", deckId: id });
  const saveCards = useDeckCommand({ kind: "save", deckId: id });
  /**
   * `opened` is the deck as this editing session first read it. The builder
   * takes its rows from it once, so later reads never replace what is on screen.
   * `basis` is what the server last confirmed. A save is compared with that
   * exact revision, so a change made elsewhere is refused, not overwritten.
   */
  const [opened, setOpened] = useState<DeckDetail | null>(null);
  const [basis, setBasis] = useState<DeckDetail | null>(null);
  if (owned.data && opened?.deck.id !== owned.data.deck.id) {
    setOpened(owned.data);
    setBasis(owned.data);
  }
  const labels = useDeckLabels(opened?.revision?.entries ?? []);
  const [query, setQuery] = useState("");
  const [sent, setSent] = useState("");
  const [colorFilter, setColorFilter] = useState("All");
  const [typeFilter, setTypeFilter] = useState("All");
  const [activeFormatName, setActiveFormatName] = useState("");
  const trimmedQuery = query.trim();
  const hasSearchQuery = trimmedQuery.length >= MIN_SEARCH_CHARS;
  useEffect(() => {
    if (!hasSearchQuery) {
      setSent("");
      return;
    }
    const timer = window.setTimeout(
      () => setSent(trimmedQuery),
      SEARCH_PAUSE_MS,
    );
    return () => window.clearTimeout(timer);
  }, [trimmedQuery, hasSearchQuery]);
  const found = useCardSearch(sent);
  const isOpenPlayDeck = isNewDraft
    ? draftMode === "open"
    : opened?.deck.mode === "open";
  const owner =
    accountState.status === "ready" && accountState.session.accountId
      ? accountState.session
      : null;

  // Fetch rich metadata (faces, mana costs, types, rules, legalities) for the opened deck's cards.
  const deckDefIds = useMemo(
    () =>
      [
        ...new Set(
          (opened?.revision?.entries ?? []).map((entry) => entry.definitionId),
        ),
      ].sort(),
    [opened?.revision?.entries],
  );
  const deckMetadata = useQuery({
    queryKey: [
      "deck-builder-metadata",
      owner?.accountId,
      owner?.sessionId,
      deckDefIds,
    ],
    enabled: Boolean(owner && services && deckDefIds.length > 0),
    staleTime: 5 * 60_000,
    retry: 1,
    queryFn: async ({ signal }): Promise<CardMetadata[]> => {
      if (!owner || !services) return [];
      const bearer = await ownerBearer(services, owner);
      const out: CardMetadata[] = [];
      for (let at = 0; at < deckDefIds.length; at += 100) {
        const res = await services.api.cardMetadata(
          bearer,
          { definitionIds: deckDefIds.slice(at, at + 100) },
          signal,
        );
        if (res.status !== "success") {
          throw new Error("Couldn’t load card metadata.");
        }
        out.push(...res.data.definitions, ...res.data.printings);
      }
      return out;
    },
  });

  // Rich search results provide full BuilderCard facts and format legality alongside catalogue search.
  const richSearch = useQuery({
    queryKey: [
      "deck-builder-rich-search",
      owner?.accountId,
      owner?.sessionId,
      sent,
    ],
    enabled: Boolean(owner && services && sent.length > 0),
    staleTime: 60_000,
    retry: 1,
    queryFn: async ({ signal }): Promise<CardMetadata[]> => {
      if (!owner || !services) return [];
      const res = await services.api.searchCardsRich(
        await ownerBearer(services, owner),
        { query: sent, limit: 60 },
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Couldn’t search card metadata.");
      }
      return res.data.items;
    },
  });

  // In Open Play, run live Scryfall search in parallel with the server catalogue
  // so every format-legal Magic card returns with minimal latency.
  const activeScryfallFormat = activeFormatName
    ? formatRulesFor(activeFormatName).scryfallKey
    : null;
  const scryfallFallback = useQuery({
    queryKey: ["open-play-scryfall-fallback", sent, activeScryfallFormat],
    enabled: Boolean(isOpenPlayDeck && sent.length >= MIN_SEARCH_CHARS),
    staleTime: 5 * 60_000,
    retry: false,
    queryFn: async ({
      signal,
    }): Promise<
      readonly {
        readonly name: string;
        readonly card: {
          readonly definitionId: string;
          readonly printingId: string | null;
        };
        readonly facts: BuilderCard;
      }[]
    > => {
      type ScryfallRawCard = {
        readonly id: string;
        readonly oracle_id?: string;
        readonly name: string;
        readonly set?: string;
        readonly collector_number?: string;
        readonly mana_cost?: string;
        readonly cmc?: number;
        readonly type_line?: string;
        readonly oracle_text?: string;
        readonly artist?: string;
        readonly colors?: readonly string[];
        readonly legalities?: Readonly<Record<string, string>>;
        readonly image_uris?: {
          readonly normal?: string;
          readonly art_crop?: string;
        };
        readonly card_faces?: readonly {
          readonly mana_cost?: string;
          readonly type_line?: string;
          readonly oracle_text?: string;
          readonly artist?: string;
          readonly colors?: readonly string[];
          readonly image_uris?: {
            readonly normal?: string;
            readonly art_crop?: string;
          };
        }[];
      };
      const diceSimilarity = (a: string, b: string): number => {
        const norm = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");
        const na = norm(a);
        const nb = norm(b);
        if (!na || !nb) return 0;
        if (na === nb) return 1;
        if (nb.includes(na)) return 0.92;
        if (na.length < 2 || nb.length < 2) return 0;
        const bigrams = new Map<string, number>();
        for (let i = 0; i < na.length - 1; i += 1) {
          const g = na.slice(i, i + 2);
          bigrams.set(g, (bigrams.get(g) ?? 0) + 1);
        }
        let overlap = 0;
        for (let i = 0; i < nb.length - 1; i += 1) {
          const g = nb.slice(i, i + 2);
          const count = bigrams.get(g) ?? 0;
          if (count > 0) {
            bigrams.set(g, count - 1);
            overlap += 1;
          }
        }
        return (2 * overlap) / (na.length - 1 + (nb.length - 1));
      };
      const isLegalForActiveFormat = (card: ScryfallRawCard): boolean => {
        if (!activeScryfallFormat || !card.legalities) return true;
        const verdict = card.legalities[activeScryfallFormat];
        return verdict === "legal" || verdict === "restricted";
      };

      const formatClause = activeScryfallFormat
        ? ` f:${activeScryfallFormat}`
        : "";
      const q = `${sent}${formatClause} game:paper -is:digital`;
      const response = await fetch(
        `https://api.scryfall.com/cards/search?q=${encodeURIComponent(q)}&order=edhrec`,
        { signal, headers: { Accept: "application/json" } },
      );
      let rawCards: ScryfallRawCard[] = [];
      if (response.ok) {
        const payload = (await response.json()) as {
          readonly data?: readonly ScryfallRawCard[];
        };
        rawCards = [...(payload.data ?? [])];
      } else if (response.status !== 404) {
        throw new Error(`Scryfall card search failed (${response.status})`);
      }

      // Typo-tolerant fallback when exact Scryfall search yields nothing
      // (plain card name queries without Scryfall syntax operators).
      if (rawCards.length === 0 && !sent.includes(":")) {
        const candidates = new Map<string, ScryfallRawCard>();
        const fuzzyTask = fetch(
          `https://api.scryfall.com/cards/named?fuzzy=${encodeURIComponent(sent)}`,
          { signal, headers: { Accept: "application/json" } },
        )
          .then(async (res) => {
            if (!res.ok) return null;
            return (await res.json()) as ScryfallRawCard;
          })
          .catch(() => null);

        const words = sent
          .split(/\s+/)
          .map((w) => w.replace(/[^a-z0-9'-]/gi, ""))
          .filter((w) => w.length >= 2);
        const longestWord = [...words].sort((a, b) => b.length - a.length)[0];
        const relaxedQuery =
          words.length >= 2 && longestWord && longestWord.length >= 4
            ? `${longestWord}${formatClause} game:paper -is:digital`
            : sent.length >= 4
              ? `${sent.slice(0, Math.max(3, Math.ceil(sent.length * 0.6)))}${formatClause} game:paper -is:digital`
              : null;

        const relaxedTask = relaxedQuery
          ? fetch(
              `https://api.scryfall.com/cards/search?q=${encodeURIComponent(relaxedQuery)}&order=edhrec`,
              { signal, headers: { Accept: "application/json" } },
            )
              .then(async (res) => {
                if (!res.ok) return [] as ScryfallRawCard[];
                const payload = (await res.json()) as {
                  readonly data?: readonly ScryfallRawCard[];
                };
                return [...(payload.data ?? [])];
              })
              .catch(() => [] as ScryfallRawCard[])
          : Promise.resolve([] as ScryfallRawCard[]);

        const [fuzzyCard, relaxedCards] = await Promise.all([
          fuzzyTask,
          relaxedTask,
        ]);
        if (fuzzyCard && isLegalForActiveFormat(fuzzyCard)) {
          candidates.set(fuzzyCard.name.toLowerCase(), fuzzyCard);
        }
        for (const card of relaxedCards) {
          if (!isLegalForActiveFormat(card)) continue;
          const key = card.name.toLowerCase();
          if (!candidates.has(key)) candidates.set(key, card);
        }
        rawCards = [...candidates.values()]
          .map((card) => ({
            card,
            score:
              fuzzyCard && card.name === fuzzyCard.name
                ? Math.max(0.95, diceSimilarity(sent, card.name))
                : diceSimilarity(sent, card.name),
          }))
          .filter((entry) => entry.score >= 0.35)
          .sort((a, b) => b.score - a.score)
          .map((entry) => entry.card);
      }

      const items: {
        readonly name: string;
        readonly card: {
          readonly definitionId: string;
          readonly printingId: string | null;
        };
        readonly facts: BuilderCard;
      }[] = [];
      for (const card of rawCards.slice(0, 60)) {
        const frontFace = card.card_faces?.[0];
        const faceUrl =
          card.image_uris?.normal ?? frontFace?.image_uris?.normal ?? "";
        const artUrl =
          card.image_uris?.art_crop ??
          frontFace?.image_uris?.art_crop ??
          faceUrl;
        if (!faceUrl) continue;
        const manaRaw = card.mana_cost ?? frontFace?.mana_cost ?? "";
        const cost = [...manaRaw.matchAll(/\{([^}]+)\}/g)]
          .map((match) => match[1] ?? "")
          .filter(Boolean);
        const facts: BuilderCard = {
          name: card.name,
          faceUrl,
          artUrl,
          cost,
          manaValue: typeof card.cmc === "number" ? card.cmc : 0,
          type: card.type_line ?? frontFace?.type_line ?? "",
          rules: card.oracle_text ?? frontFace?.oracle_text ?? "",
          artist: card.artist ?? frontFace?.artist ?? null,
          colors: card.colors ?? frontFace?.colors ?? [],
          legality: card.legalities ?? null,
          printing:
            card.set && card.collector_number
              ? { set: card.set.toUpperCase(), number: card.collector_number }
              : null,
        };
        items.push({
          name: card.name,
          card: {
            definitionId: card.oracle_id ?? card.id,
            printingId: null,
          },
          facts,
        });
      }
      return items;
    },
  });

  const customVault = useQuery({
    queryKey: ["open-play-builder-custom-cards", owner?.accountId, owner?.sessionId],
    enabled: Boolean(isOpenPlayDeck && owner && services),
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const res = await services.api.listCustomCards(
        await ownerBearer(services, owner),
        { limit: 100, includeArchived: false },
        signal,
      );
      return res.status === "success" ? res.data.items : [];
    },
  });

  // Resolve authenticated custom card front-face art into ref-counted blob URLs.
  const [customArtUrls, setCustomArtUrls] = useState<ReadonlyMap<string, string>>(
    () => new Map(),
  );
  useEffect(() => {
    const cards = customVault.data ?? [];
    if (!isOpenPlayDeck || !owner || !services || cards.length === 0) {
      setCustomArtUrls(new Map());
      return;
    }
    const apiOrigin = services.api.origin;
    const targets: Array<{ revisionId: string; path: string }> = [];
    for (const card of cards) {
      const rev = card.currentRevision;
      const frontArt = rev.art.find((a) => a.faceIndex === 0);
      if (frontArt?.hasArt) {
        targets.push({
          revisionId: rev.revisionId,
          path: `/v1/custom-cards/revisions/${rev.revisionId}/art/0`,
        });
      }
    }
    if (targets.length === 0) {
      setCustomArtUrls(new Map());
      return;
    }
    let active = true;
    const acquiredPaths: string[] = [];
    void ownerBearer(services, owner).then(async (bearer) => {
      if (!active) return;
      const resolvedEntries = await Promise.all(
        targets.map(async ({ revisionId, path }) => {
          const url = await acquireCustomArtUrl(apiOrigin, path, bearer);
          if (url) acquiredPaths.push(path);
          return [revisionId, url] as const;
        }),
      );
      if (!active) {
        for (const path of acquiredPaths) {
          releaseCustomArtUrl(apiOrigin, path);
        }
        return;
      }
      const next = new Map<string, string>();
      for (const [revisionId, url] of resolvedEntries) {
        if (url) next.set(revisionId, url);
      }
      setCustomArtUrls(next);
    });
    return () => {
      active = false;
      for (const path of acquiredPaths) {
        releaseCustomArtUrl(apiOrigin, path);
      }
    };
  }, [isOpenPlayDeck, owner, services, customVault.data]);

  const customFactsByRevisionId = useMemo(() => {
    const map = new Map<string, BuilderCard>();
    if (!isOpenPlayDeck) return map;
    for (const card of customVault.data ?? []) {
      const rev = card.currentRevision;
      const frontFace = rev.faces[0];
      const frontArt = rev.art.find((a) => a.faceIndex === 0);
      const artUrl = customArtUrls.get(rev.revisionId) ?? "";
      const manaRaw = frontFace?.manaCost ?? "";
      const cost = [...manaRaw.matchAll(/\{([^}]+)\}/g)]
        .map((match) => match[1] ?? "")
        .filter(Boolean);
      let manaValue = 0;
      const derivedColors = new Set<string>(frontFace?.colorIndicator ?? []);
      for (const symbol of cost) {
        const upper = symbol.toUpperCase();
        if (/^\d+$/.test(upper)) {
          manaValue += Number(upper);
        } else if (upper !== "X" && upper !== "Y" && upper !== "Z") {
          manaValue += 1;
        }
        for (const color of WUBRG_ORDER) {
          if (upper.includes(color)) derivedColors.add(color);
        }
      }
      map.set(rev.revisionId, {
        name: rev.name,
        faceUrl: artUrl,
        artUrl,
        cost,
        manaValue,
        type: frontFace?.typeLine ?? "Custom Card",
        rules: frontFace?.oracleText ?? "",
        artist: frontArt?.artist ?? null,
        colors: WUBRG_ORDER.filter((color) => derivedColors.has(color)),
        legality: null,
        printing: null,
      });
    }
    return map;
  }, [isOpenPlayDeck, customVault.data, customArtUrls]);

  // Accumulate seen card metadata across searches so cards added to the deck retain art/cost/legality.
  const seenFactsRef = useRef<Map<string, BuilderCard>>(new Map());
  const richFactsByName = useMemo(() => {
    const map = new Map(seenFactsRef.current);
    for (const meta of deckMetadata.data ?? []) {
      map.set(cardKey(meta.name), builderCardFromMetadata(meta));
    }
    for (const meta of richSearch.data ?? []) {
      map.set(cardKey(meta.name), builderCardFromMetadata(meta));
    }
    for (const item of scryfallFallback.data ?? []) {
      map.set(cardKey(item.name), item.facts);
    }
    for (const facts of customFactsByRevisionId.values()) {
      map.set(cardKey(facts.name), facts);
    }
    seenFactsRef.current = map;
    return map;
  }, [
    deckMetadata.data,
    richSearch.data,
    scryfallFallback.data,
    customFactsByRevisionId,
  ]);

  const customNames = useMemo(
    () =>
      new Map(
        (customVault.data ?? []).map((card) => [
          card.currentRevision.revisionId,
          card.currentRevision.name,
        ]),
      ),
    [customVault.data],
  );
  const customNameKeys = useMemo(
    () => new Set([...customNames.values()].map(cardKey)),
    [customNames],
  );
  const results = useMemo(() => {
    const q = sent.toLowerCase();
    const customMatches = isOpenPlayDeck
      ? (customVault.data ?? [])
          .filter(
            (card) =>
              card.currentRevision.stage2Playable &&
              (!q || card.currentRevision.name.toLowerCase().includes(q)),
          )
          .map((card) => {
            const facts = customFactsByRevisionId.get(
              card.currentRevision.revisionId,
            );
            return {
              name: card.currentRevision.name,
              customCardRevisionId: card.currentRevision.revisionId,
              ...(facts ? { facts } : {}),
            };
          })
      : [];
    const richItems = richSearch.data ?? [];
    const seenDefinitions = new Set<string>();
    const officialMatches =
      richItems.length > 0
        ? richItems
            .filter((meta) => {
              if (seenDefinitions.has(meta.definitionId)) return false;
              seenDefinitions.add(meta.definitionId);
              return true;
            })
            .map((meta) => {
              const facts = builderCardFromMetadata(meta);
              return {
                name: meta.name,
                card: {
                  definitionId: meta.definitionId,
                  printingId: meta.printingId,
                },
                facts,
              };
            })
            .filter(
              (entry) =>
                (!activeFormatName ||
                  isCardLegalInFormat(entry.facts, activeFormatName)) &&
                matchesBuilderColorFilter(entry.facts, colorFilter) &&
                matchesBuilderTypeFilter(entry.facts, typeFilter),
            )
        : (scryfallFallback.data?.length ?? 0) > 0
          ? (scryfallFallback.data ?? []).filter(
              (entry) =>
                (!activeFormatName ||
                  isCardLegalInFormat(entry.facts, activeFormatName)) &&
                matchesBuilderColorFilter(entry.facts, colorFilter) &&
                matchesBuilderTypeFilter(entry.facts, typeFilter),
            )
          : (found.data?.pages ?? [])
              .flatMap((page) =>
                page.items.map((card) => {
                  const facts = richFactsByName.get(cardKey(card.name));
                  return {
                    name: card.name,
                    card: { definitionId: card.id, printingId: null },
                    ...(facts ? { facts } : {}),
                  };
                }),
              )
              .filter(
                (entry) =>
                  !entry.facts ||
                  ((!activeFormatName ||
                    isCardLegalInFormat(entry.facts, activeFormatName)) &&
                    matchesBuilderColorFilter(entry.facts, colorFilter) &&
                    matchesBuilderTypeFilter(entry.facts, typeFilter)),
              );
    return [...customMatches, ...officialMatches];
  }, [
    found.data,
    richSearch.data,
    scryfallFallback.data,
    richFactsByName,
    activeFormatName,
    colorFilter,
    typeFilter,
    isOpenPlayDeck,
    customVault.data,
    customFactsByRevisionId,
    sent,
  ]);
  const lines = useMemo(
    () =>
      opened && labels.data
        ? linesFrom(opened, labels.data, customNames).lines
        : null,
    [opened, labels.data, customNames],
  );
  const activeRevisionId = basis?.revision?.id ?? null;
  const isCommanderDeck = isCommanderFormatLabel(basis?.deck.format.name ?? "");
  const serverBracket = useQuery({
    queryKey: [
      "deck-bracket-badge",
      accountState.status === "ready" ? accountState.session.accountId : null,
      activeRevisionId,
    ],
    enabled:
      accountState.status === "ready" &&
      !!accountState.session.accountId &&
      !!services &&
      !!activeRevisionId &&
      isCommanderDeck,
    staleTime: 60_000,
    retry: 0,
    queryFn: async ({ signal }) => {
      if (
        accountState.status !== "ready" ||
        !accountState.session.accountId ||
        !services ||
        !activeRevisionId
      ) {
        return null;
      }
      const bearer = await ownerBearer(services, {
        ...accountState.session,
        accountId: accountState.session.accountId,
      });
      const res = await services.api.deckBracketBadge(
        bearer,
        activeRevisionId,
        signal,
      );
      return res.status === "success" ? res.data : null;
    },
  });

  if (accountGap) return { status: accountGap };
  if (isNewDraft) {
    if (formatGap) return { status: formatGap };
    const standardFormatId = formats.find(
      (choice) => choice.name.toLowerCase() === "standard",
    )?.id;
    const initialFormatId =
      formats.find((choice) => choice.id === requestedFormatId)?.id ??
      standardFormatId ??
      formats[0]?.id;
    if (!initialFormatId) return { status: "loading" };
    return {
      status: "ready",
      deck: {
        id: "new",
        name: "Untitled",
        formatId: initialFormatId,
        mode: draftMode,
        lines: [],
        appearance: null,
        faceCard: null,
      },
      formats,
      appearanceOptions,
      canChooseFaceCard: true,
      showsOnBox: () => true,
      facts: (name) => richFactsByName.get(cardKey(name)),
      legality:
        richFactsByName.size > 0
          ? (name, format) => {
              const key = cardKey(name);
              if (isOpenPlayDeck && customNameKeys.has(key)) return "legal";
              const card = richFactsByName.get(key);
              const verdict = lookupFormatLegality(card?.legality, format.name);
              return verdict === "not-legal" ? "not-legal" : "legal";
            }
          : null,
      printingOf: () => null,
      search: {
        query,
        setQuery,
        setFormat: setActiveFormatName,
        filters: {
          color: colorFilter,
          setColor: setColorFilter,
          type: typeFilter,
          setType: setTypeFilter,
        },
        state:
          !hasSearchQuery
            ? isOpenPlayDeck && results.length > 0
              ? "ready"
              : "idle"
            : found.isError && richSearch.isError && scryfallFallback.isError
              ? "failed"
              : sent !== trimmedQuery ||
                  (isOpenPlayDeck
                    ? !richSearch.data?.length && scryfallFallback.isPending
                    : (richSearch.isPending && found.isPending) ||
                      (!richSearch.data?.length && found.isPending))
                ? "loading"
                : !richSearch.data?.length &&
                    !scryfallFallback.data?.length &&
                    found.isError
                  ? "failed"
                  : "ready",
        results,
      },
      hasCardsFailed: found.isError,
      serverBracketBadge: null,
      save: async (draft) => {
        if (!owner || !services || !owner.accountId) {
          return failed("Sign in to save decks.");
        }
        const entries = entriesFrom(draft.lines, [], []);
        if (entries.status === "fail") {
          return failed(`Couldn’t match ${entries.name}. Remove it, then save.`);
        }
        const created = await submit(createDraftDeck, {
          kind: "create",
          command: {
            name: draft.name.trim() || "Untitled",
            mode: draftMode,
            formatId: draft.formatId,
          },
        });
        if (created.status === "fail") return created;
        const newDeckId = created.value;
        try {
          const bearer = await ownerBearer(services, {
            ...owner,
            accountId: owner.accountId,
          });
          const detailRes = await services.api.deck(bearer, newDeckId);
          if (detailRes.status === "success") {
            let current = detailRes.data;
            const held = settingsOf(current.deck);
            const chosen = draft.appearance
              ? appearanceOf(draft.appearance)
              : null;
            const wanted = {
              ...held,
              name: draft.name.trim() || "Untitled",
              formatId: draft.formatId,
              appearance: chosen ?? held.appearance,
            };
            if (!sameAppearance(wanted.appearance, held.appearance)) {
              const setRes = await services.api.changeDeckSettings(bearer, {
                requestId: crypto.randomUUID(),
                deckId: newDeckId,
                expected: held,
                settings: wanted,
              });
              if (setRes.status === "success") {
                const refreshed = await services.api.deck(bearer, newDeckId);
                if (refreshed.status === "success") current = refreshed.data;
              }
            }
            if (
              entries.entries.length > 0 ||
              entries.customEntries.length > 0
            ) {
              const saveRes = await services.api.saveDeck(bearer, {
                requestId: crypto.randomUUID(),
                deckId: newDeckId,
                expectedRevisionId: current.deck.currentRevisionId,
                entries: entries.entries,
                ...(entries.customEntries.length > 0
                  ? { customEntries: entries.customEntries }
                  : {}),
              });
              if (saveRes.status !== "success") {
                return failed(
                  saveRes.status === "fail"
                    ? refusalMessage(saveRes.data)
                    : "Deck created, but couldn’t save cards.",
                );
              }
            }
            const faceLine = draft.lines.find(
              (line) => line.name === draft.faceCard,
            );
            if (faceLine?.card || faceLine?.customCardRevisionId) {
              const refreshed = await services.api.deck(bearer, newDeckId);
              const latest =
                refreshed.status === "success" ? refreshed.data : current;
              const expected = settingsOf(latest.deck);
              await services.api.changeDeckSettings(bearer, {
                requestId: crypto.randomUUID(),
                deckId: newDeckId,
                expected,
                settings: {
                  ...expected,
                  ...(faceLine.card
                    ? { faceCardId: faceLine.card.definitionId }
                    : {
                        faceCustomCardRevisionId:
                          faceLine.customCardRevisionId,
                      }),
                },
              });
            }
          }
          await queries.invalidateQueries({
            queryKey: ["deck-library", owner.accountId],
          });
          void navigate(`/decks/${newDeckId}`, { replace: true });
          return succeeded(undefined);
        } catch {
          return failed("Couldn’t save deck.");
        }
      },
      duplicate: null,
      remove: null,
    };
  }
  if (!isValidId) return { status: "missing" };
  if (owned.isError || labels.isError) return { status: "unavailable" };
  if (!opened || !basis || !lines || !labels.data) return { status: "loading" };
  if (formatGap) return { status: formatGap };
  const names = labels.data;
  /** Adopts what the server now holds as the basis for the next save. */
  const rebase = async (): Promise<DeckDetail | null> => {
    const fresh = await owned.refetch();
    if (fresh.data) setBasis(fresh.data);
    return fresh.data ?? null;
  };
  const nameOf = (definitionId: string | undefined): string | null =>
    names.cards.find((card) => card.id === definitionId)?.name ?? null;
  const currentFaceName =
    opened.deck.faceCard?.kind === "official"
      ? nameOf(opened.deck.faceCard.definitionId)
      : opened.deck.faceCard?.kind === "custom"
        ? (customNames.get(opened.deck.faceCard.customCardRevisionId) ?? null)
        : null;
  return {
    status: "ready",
    deck: {
      id: opened.deck.id,
      name: opened.deck.name,
      formatId: opened.deck.format.id,
      mode: opened.deck.mode,
      lines,
      appearance: selectionOf(opened.deck.appearance),
      faceCard: currentFaceName,
    },
    formats,
    appearanceOptions,
    canChooseFaceCard: true,
    // Every published printing carries its official art.
    showsOnBox: () => true,
    facts: (name) => richFactsByName.get(cardKey(name)),
    legality:
      richFactsByName.size > 0
        ? (name, format) => {
            const key = cardKey(name);
            if (isOpenPlayDeck && customNameKeys.has(key)) return "legal";
            const card = richFactsByName.get(key);
            const verdict = lookupFormatLegality(card?.legality, format.name);
            // Only explicitly ineligible cards are blocked; unindexed cards are verified server-side.
            return verdict === "not-legal" ? "not-legal" : "legal";
          }
        : null,
    printingOf: (line) => printingLabel(line, names),
    search: {
      query,
      setQuery,
      setFormat: setActiveFormatName,
      filters: {
        color: colorFilter,
        setColor: setColorFilter,
        type: typeFilter,
        setType: setTypeFilter,
      },
      state:
        !hasSearchQuery
          ? isOpenPlayDeck && results.length > 0
            ? "ready"
            : "idle"
          : found.isError && richSearch.isError && scryfallFallback.isError
            ? "failed"
            : sent !== trimmedQuery ||
                (isOpenPlayDeck
                  ? !richSearch.data?.length && scryfallFallback.isPending
                  : (richSearch.isPending && found.isPending) ||
                    (!richSearch.data?.length && found.isPending))
              ? "loading"
              : !richSearch.data?.length &&
                  !scryfallFallback.data?.length &&
                  found.isError
                ? "failed"
                : "ready",
      results,
    },
    hasCardsFailed: found.isError,
    serverBracketBadge: serverBracket.data ?? null,
    save: async (draft) => {
      // Entries in a section the builder does not show are saved back as the server holds them.
      const mapped = linesFrom(basis, names, customNames);
      const entries = entriesFrom(draft.lines, mapped.kept, mapped.keptCustom);
      if (entries.status === "fail")
        return failed(`Couldn’t match ${entries.name}. Remove it, then save.`);
      /** What the server holds, refreshed after each step of this save. */
      let current = basis;
      const held = settingsOf(basis.deck);
      const chosen = draft.appearance ? appearanceOf(draft.appearance) : null;
      const wanted = {
        ...held,
        name: draft.name.trim(),
        formatId: draft.formatId,
        appearance: chosen ?? held.appearance,
      };
      if (
        wanted.name !== held.name ||
        wanted.formatId !== held.formatId ||
        !sameAppearance(wanted.appearance, held.appearance)
      ) {
        const changed = await submit(changeSettings, {
          kind: "settings",
          command: { deckId: id, expected: held, settings: wanted },
        });
        if (changed.status === "fail") return changed;
        // The name and format are saved even if the cards are then refused.
        current = (await rebase()) ?? current;
      }
      if (
        !sameEntries(entries.entries, basis.revision?.entries ?? []) ||
        !sameCustomEntries(
          entries.customEntries,
          basis.revision?.customEntries ?? [],
        )
      ) {
        const saved = await submit(saveCards, {
          kind: "save",
          command: {
            deckId: id,
            expectedRevisionId: basis.deck.currentRevisionId,
            entries: entries.entries,
            ...(entries.customEntries.length > 0
              ? { customEntries: entries.customEntries }
              : {}),
          },
        });
        if (saved.status === "fail") return saved;
        current = (await rebase()) ?? current;
      }
      // The face card is set last, once the cards it names are saved.
      const faceLine = draft.lines.find((line) => line.name === draft.faceCard);
      const currentOfficialFaceId =
        current.deck.faceCard?.kind === "official"
          ? current.deck.faceCard.definitionId
          : null;
      const currentCustomFaceId =
        current.deck.faceCard?.kind === "custom"
          ? current.deck.faceCard.customCardRevisionId
          : null;
      if (
        faceLine?.card &&
        faceLine.card.definitionId !== currentOfficialFaceId
      ) {
        const expected = settingsOf(current.deck);
        const faced = await submit(changeSettings, {
          kind: "settings",
          command: {
            deckId: id,
            expected,
            settings: {
              ...expected,
              faceCardId: faceLine.card.definitionId,
            },
          },
        });
        if (faced.status === "fail") return faced;
        await rebase();
      } else if (
        faceLine?.customCardRevisionId &&
        faceLine.customCardRevisionId !== currentCustomFaceId
      ) {
        const expected = settingsOf(current.deck);
        const faced = await submit(changeSettings, {
          kind: "settings",
          command: {
            deckId: id,
            expected,
            settings: {
              ...expected,
              faceCustomCardRevisionId: faceLine.customCardRevisionId,
            },
          },
        });
        if (faced.status === "fail") return faced;
        await rebase();
      }
      return succeeded(undefined);
    },
    duplicate:
      accountState.status === "ready" &&
      accountState.session.accountId &&
      services
        ? async (draft) => {
            const owner = accountState.session;
            if (!owner.accountId) return failed("Sign in to duplicate decks.");
            try {
              const bearer = await ownerBearer(services, {
                ...owner,
                accountId: owner.accountId,
              });
              const copyName = `${draft.name.trim().slice(0, 56)} (Copy)`;
              const res = await services.api.duplicateDeck(bearer, id, {
                requestId: crypto.randomUUID(),
                name: copyName,
              });
              if (res.status !== "success") {
                return failed("Couldn’t duplicate deck.");
              }
              await queries.invalidateQueries({
                queryKey: ["deck-library", owner.accountId],
              });
              return succeeded(undefined);
            } catch {
              return failed("Couldn’t reach the server.");
            }
          }
        : null,
    remove:
      accountState.status === "ready" &&
      accountState.session.accountId &&
      services
        ? async () => {
            const owner = accountState.session;
            if (!owner.accountId) return failed("Sign in to delete decks.");
            try {
              const bearer = await ownerBearer(services, {
                ...owner,
                accountId: owner.accountId,
              });
              const res = await services.api.deleteDeck(
                bearer,
                id,
                crypto.randomUUID(),
              );
              if (res.status !== "success") {
                return failed("Couldn’t delete deck.");
              }
              await queries.invalidateQueries({
                queryKey: ["deck-library", owner.accountId],
              });
              return succeeded(undefined);
            } catch {
              return failed("Couldn’t reach the server.");
            }
          }
        : null,
  };
}
