import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAtom } from "jotai";
import {
  identifierSchema,
  isUnlimitedBasicLandPrinting,
  UNLIMITED_BASIC_LAND_PRINTINGS,
  type CardMetadata,
  type DeckDetail,
} from "@spellwake/application-contracts";
import type { ManaColor } from "@spellwake/deck-box";
import {
  accountLastFormatAtoms,
  deckIssuesCacheAtom,
} from "../atoms/deck-shelf";
import type { MtgColorFilterValue } from "../components/ColorSelector";
import { useAccount } from "../auth/AccountProvider";
import { useConnectedCards } from "../collection/connected-cards";
import { ownerBearer, useDeckLibrary } from "../data/account";
import { cardKey, type BuilderCard } from "../data/builder-catalogue";
import { isExcludedCatalogueCard } from "../data/catalogue-policy";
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
import { inferDeckFormat, isCardLegalInFormat } from "../data/deck-rules";
import { useDeckImportCommand } from "../data/deck-import-command";
import {
  importEntries,
  reconcileCollectionImportEntries,
} from "../data/deck-import-flow";
import {
  parseDeckMetadataHeader,
  parseForgeMetadataName,
  resolveImportedAppearance,
} from "../data/spellwake-list-format";
import { useCardSearch, useDeckLabels } from "../data/catalogue";
import type { DeckJournal } from "../data/deck-journal";
import {
  useDeckCommand,
  useDeckFormats,
  useOwnedDeck,
} from "../data/deck-commands";
import {
  appearanceOf,
  resolveDefaultSelection,
  sameAppearance,
  useAccountDefaultSelection,
  useConnectedAppearanceOptions,
} from "../cosmetics/connected-cosmetics";
import {
  appearanceForSettings,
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
 * Settles any unresolved prior attempt in this journal slot without replaying
 * stale deck edits, returning the latest journal state to build on.
 */
async function settlePriorAttempt(
  command: Command,
  kind: CommandDraft["kind"],
  expectedOverride?: DeckJournal | null,
): Promise<
  | {
      status: "ready";
      expected: DeckJournal | null;
      priorAccepted?: DeckJournal;
    }
  | { status: "fail"; message: string }
> {
  if (command.journal.status === "unavailable") {
    await command.clearStale();
    return { status: "ready", expected: null };
  }
  const last =
    expectedOverride !== undefined
      ? expectedOverride
      : command.journal.status === "saved"
        ? command.journal.value
        : null;
  if (last?.state !== "unresolved") {
    return { status: "ready", expected: last };
  }
  try {
    const settled = await command.run.mutateAsync({
      type: "recover",
      expected: last,
      ...(kind !== "create" ? { checkOnly: true } : {}),
    });
    if (settled.state === "accepted") {
      return { status: "ready", expected: settled, priorAccepted: settled };
    }
    if (settled.state === "rejected") {
      return { status: "ready", expected: settled };
    }
    // checkOnly confirmed the prior attempt was unknown and cleared the slot.
    return { status: "ready", expected: null };
  } catch (error) {
    const message =
      error instanceof Error ? error.message : "Couldn’t reach the server.";
    if (
      kind !== "create" &&
      !message.includes("reach the server") &&
      !message.includes("Still saving")
    ) {
      await command.clearStale();
      return { status: "ready", expected: null };
    }
    return { status: "fail", message };
  }
}

/**
 * Sends one command through its journal, settling any prior unresolved attempt
 * cleanly before submitting the current draft.
 */
async function submit(
  command: Command,
  draft: CommandDraft,
  expectedOverride?: DeckJournal | null,
): Promise<Outcome<string> & { journal?: DeckJournal }> {
  const settled = await settlePriorAttempt(
    command,
    draft.kind,
    expectedOverride,
  );
  if (settled.status === "fail") return settled;
  if (draft.kind === "create" && settled.priorAccepted?.state === "accepted") {
    return {
      ...succeeded(settled.priorAccepted.ack.resourceId),
      journal: settled.priorAccepted,
    };
  }
  try {
    const journal = await command.run.mutateAsync({
      type: "submit",
      expected: settled.expected,
      draft,
    });
    if (journal.state === "accepted")
      return { ...succeeded(journal.ack.resourceId), journal };
    return failed(
      journal.state === "rejected"
        ? refusalMessage(journal.errors)
        : "Couldn’t confirm the save. Try again.",
    );
  } catch (error) {
    return failed(
      error instanceof Error
        ? error.message
        : "Couldn’t reach the server. Try again.",
    );
  }
}

/** Every format, read page by page. The list is short and the screen filters by it. */
function useFormats(): {
  formats: readonly FormatChoice[];
  gap: SourceGap | null;
  refetch: () => void;
} {
  const query = useDeckFormats();
  const { hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage } = query;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage && !isFetchNextPageError) {
      void fetchNextPage();
    }
  }, [hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage]);
  const formats = useMemo(
    () =>
      (query.data?.pages ?? [])
        .flatMap((page) => page.items.map(({ id, name }) => ({ id, name })))
        .sort((a, b) => a.name.localeCompare(b.name)),
    [query.data],
  );
  return {
    formats,
    gap:
      query.isError && formats.length === 0
        ? "unavailable"
        : query.isPending || (hasNextPage && !isFetchNextPageError)
          ? "loading"
          : null,
    refetch: () => {
      void query.refetch();
    },
  };
}

export function useConnectedDeckShelf(mode: PlayMode): DeckShelfSource {
  const accountGap = useAccountGap();
  const library = useDeckLibrary();
  const { formats, gap: formatGap, refetch: refetchFormats } = useFormats();
  const create = useDeckCommand({ kind: "create" });
  const importCommand = useDeckImportCommand();
  const collectionCardsForImport = useConnectedCards(mode === "collection");
  const accountDefaults = useAccountDefaultSelection();
  const appearanceOptions = useConnectedAppearanceOptions();
  const { state, services } = useAccount();
  const [lastFormatId, rememberFormat] = useAtom(accountLastFormatAtoms[mode]);
  const [issuesCache] = useAtom(deckIssuesCacheAtom);
  // Search and the format filter work on the whole shelf, so the whole shelf is read.
  const { hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage } = library;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage && !isFetchNextPageError) {
      void fetchNextPage();
    }
  }, [hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage]);
  const modeDecks = useMemo(
    () =>
      (library.data?.pages ?? [])
        .flatMap((page) => page.items)
        .filter((deck) => deck.mode === mode),
    [library.data, mode],
  );
  const decks = useMemo(
    () =>
      modeDecks.map((deck) => {
        const cached = issuesCache[deck.id];
        const baseIssues = !deck.currentRevisionId
          ? ["Empty deck."]
          : cached &&
              cached.revisionId === deck.currentRevisionId &&
              cached.formatId === deck.format.id
            ? cached.issues
            : [];
        const issues =
          deck.cardPool?.eligible === false
            ? [
                ...baseIssues,
                "Contains cards outside " + deck.cardPool.name + ".",
              ]
            : baseIssues;
        return {
          id: deck.id,
          name: deck.name,
          format: { id: deck.format.id, name: deck.format.name },
          cardPool: deck.cardPool ?? null,
          // Deck colors are computed server-side in `app.read_my_deck_library` (WUBRG order)
          // so the shelf renders immediately without an N+1+M client waterfall.
          appearance: {
            colors: (deck.colorIdentity ?? []) as readonly ManaColor[],
            faceArt:
              deck.faceCard?.kind === "official"
                ? toArtCropUrl(deck.faceCard.artUrl)
                : null,
          },
          ...(issues.length > 0 ? { issues } : {}),
        };
      }),
    [modeDecks, issuesCache],
  );
  if (accountGap) return { status: accountGap };
  const retryShelf = () => {
    void library.refetch();
    refetchFormats();
  };
  if (library.isError && !library.data) return { status: "unavailable", retry: retryShelf };
  if (library.isPending || hasNextPage) {
    return { status: "loading" };
  }
  if (formatGap) {
    return formatGap === "unavailable"
      ? { status: formatGap, retry: retryShelf }
      : { status: formatGap };
  }
  return {
    status: "ready",
    decks,
    formats,
    lastFormatId,
    rememberFormat,
    importLoading:
      mode === "collection" && collectionCardsForImport.status === "loading",
    createDeck: async (formatId) => {
      const result = await submit(create, {
        kind: "create",
        command: { name: "Untitled", mode, formatId },
      });
      return result.status === "success"
        ? succeeded({ deckId: result.value })
        : result;
    },
    importDeck: async (formatId, text, name, options) => {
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
        // A deep link can open the dialog before the shelf has its inventory.
        // Recover an existing import first, but never submit an unfiltered list.
        if (mode === "collection") {
          if (collectionCardsForImport.status !== "ready")
            return failed("Your collection hasn’t loaded yet. Try again.");
          if (collectionCardsForImport.failure)
            return failed("Couldn’t load your full collection. Refresh and try again.");
        }
        const bearer = await ownerBearer(services, owner);
        const found = await importEntries(
          services.api,
          bearer,
          text,
          () => pause(600),
          { strictPrintingHints: mode === "collection" },
        );
        if (found.status !== "found") return failed(IMPORT_FAILED);
        let entriesToImport = found.entries;
        let importedCount = found.importedCount;
        let totalCount = found.totalCount;
        let missingCount = found.missingCount;
        const missingNames: string[] = [...(found.missingNames ?? [])];
        if (
          mode === "collection" &&
          collectionCardsForImport.status === "ready"
        ) {
          const ownedPrintingsByDef = new Map<
            string,
            { printingId: string; available: number; flavorName?: string | null }[]
          >();
          const unlimitedBasicPrintingByDef = new Map<string, string>();
          for (const card of collectionCardsForImport.cards) {
            const ownedList: {
              printingId: string;
              available: number;
              flavorName?: string | null;
            }[] = [];
            for (const p of card.printings) {
              if (p.isUnlimitedBasic) {
                unlimitedBasicPrintingByDef.set(card.id, p.id);
              }
              if (p.copies > 0) {
                ownedList.push({
                  printingId: p.id,
                  available: p.copies,
                  flavorName: p.flavorName ?? null,
                });
              }
            }
            if (ownedList.length > 0) {
              ownedPrintingsByDef.set(card.id, ownedList);
            }
          }
          const reconciled = reconcileCollectionImportEntries(
            found.entries,
            { ownedPrintingsByDef, unlimitedBasicPrintingByDef },
            found.totalCount,
            found.flexibleFlavorPrintings,
            found.nameByDef,
          );
          entriesToImport = reconciled.entries;
          importedCount = reconciled.importedCount;
          totalCount = reconciled.totalCount;
          missingCount = reconciled.missingCount;
          for (const label of reconciled.missingNames) {
            if (!missingNames.includes(label)) {
              missingNames.push(label);
            }
          }
        }
        const deckMeta = parseDeckMetadataHeader(text);
        // Honor an explicitly chosen format; otherwise prefer export metadata or auto-detect.
        let resolvedFormatId = formatId;
        const formatFromMeta = options?.explicitFormat
          ? undefined
          : deckMeta?.formatId
            ? formats.find((f) => f.id === deckMeta.formatId)
            : deckMeta?.format
              ? formats.find(
                  (f) => f.name.toLowerCase() === deckMeta.format!.toLowerCase(),
                )
              : undefined;
        const importedPool =
          mode === "open" && !options?.explicitFormat && deckMeta?.cardPoolId;
        if (importedPool) resolvedFormatId = importedPool;
        else if (formatFromMeta) {
          resolvedFormatId = formatFromMeta.id;
        }
        const metaByDef = new Map<string, BuilderCard>();
        try {
          const uniqueDefs = [
            ...new Set(entriesToImport.map((entry) => entry.definitionId)),
          ].slice(0, 100);
          if (uniqueDefs.length > 0) {
            const metaRes = await services.api.cardMetadata(bearer, {
              definitionIds: uniqueDefs,
            });
            if (metaRes.status === "success") {
              for (const meta of metaRes.data.definitions) {
                metaByDef.set(meta.definitionId, builderCardFromMetadata(meta));
              }
              if (
                !options?.explicitFormat &&
                !formatFromMeta &&
                !importedPool
              ) {
                const inferred = inferDeckFormat({
                  entries: entriesToImport,
                  formats,
                  lookup: (entry) =>
                    entry.definitionId
                      ? metaByDef.get(entry.definitionId)
                      : undefined,
                });
                if (inferred) {
                  resolvedFormatId = inferred.id;
                }
              }
            }
          }
        } catch {
          // Non-critical: fall back to the caller-provided formatId.
        }
        const deckName =
          deckMeta?.name?.trim().slice(0, 120) ||
          parseForgeMetadataName(text)?.slice(0, 120) ||
          name?.trim().slice(0, 120) ||
          "Untitled";
        let journal = await importCommand.run.mutateAsync({
          type: "submit",
          expected,
          draft: {
            name: deckName,
            mode,
            formatId: resolvedFormatId,
            entries: entriesToImport,
          },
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
        if (journal.state === "accepted") {
          const importedDeckId = journal.ack.resourceId;
          if (deckMeta?.appearance || deckMeta?.faceCard) {
            try {
              const opened = await services.api.deck(bearer, importedDeckId);
              if (opened.status === "success") {
                const expectedSettings = settingsOf(opened.data.deck);
                const ownedItems =
                  appearanceOptions.items.state === "ready"
                    ? appearanceOptions.items.items
                    : [];
                const resolvedAppearance = deckMeta.appearance
                  ? resolveImportedAppearance(
                      deckMeta.appearance,
                      ownedItems,
                      accountDefaults.defaults,
                    )
                  : null;
                let faceCardId: string | undefined;
                let facePrintingId: string | undefined;
                if (deckMeta.faceCard) {
                  const needle = deckMeta.faceCard.name.trim().toLowerCase();
                  for (const [defId, card] of metaByDef.entries()) {
                    if (
                      card.name.trim().toLowerCase() === needle ||
                      card.flavorName?.trim().toLowerCase() === needle
                    ) {
                      faceCardId = defId;
                      break;
                    }
                  }
                  if (!faceCardId && typeof services.api.resolveCardNames === "function") {
                    const resolvedFace = await services.api.resolveCardNames(
                      bearer,
                      [deckMeta.faceCard.name],
                    );
                    const faceItem =
                      resolvedFace.status === "success"
                        ? resolvedFace.data.items[0]
                        : undefined;
                    if (
                      faceItem?.state === "resolved" &&
                      faceItem.definitionId &&
                      entriesToImport.some(
                        (entry) => entry.definitionId === faceItem.definitionId,
                      )
                    ) {
                      faceCardId = faceItem.definitionId;
                      if (
                        faceItem.printingId &&
                        entriesToImport.some(
                          (entry) =>
                            entry.definitionId === faceItem.definitionId &&
                            entry.printingId === faceItem.printingId,
                        )
                      ) {
                        facePrintingId = faceItem.printingId;
                      }
                    }
                  }
                  if (faceCardId && deckMeta.faceCard.setCode) {
                    const wantedPrint = await services.api.namedPrintings(
                      bearer,
                      deckMeta.faceCard.name,
                      {
                        setCode: deckMeta.faceCard.setCode,
                        ...(deckMeta.faceCard.collectorNumber
                          ? {
                              collectorNumber:
                                deckMeta.faceCard.collectorNumber,
                            }
                          : {}),
                      },
                    );
                    if (wantedPrint.status === "success") {
                      const matched = wantedPrint.data.items.find((item) =>
                        entriesToImport.some(
                          (entry) =>
                            entry.definitionId === faceCardId &&
                            entry.printingId === item.id,
                        ),
                      );
                      if (matched) facePrintingId = matched.id;
                    }
                  }
                  if (faceCardId && !facePrintingId) {
                    const entryMatch = entriesToImport.find(
                      (entry) =>
                        entry.definitionId === faceCardId && entry.printingId,
                    );
                    if (entryMatch?.printingId) {
                      facePrintingId = entryMatch.printingId;
                    }
                  }
                }
                const nextAppearance = appearanceForSettings(
                  resolvedAppearance,
                  expectedSettings.appearance,
                );
                if (
                  !sameAppearance(nextAppearance, expectedSettings.appearance) ||
                  faceCardId !== undefined
                ) {
                  await services.api.changeDeckSettings(bearer, {
                    requestId: crypto.randomUUID(),
                    deckId: importedDeckId,
                    expected: expectedSettings,
                    settings: {
                      ...expectedSettings,
                      appearance: nextAppearance,
                      ...(faceCardId !== undefined
                        ? {
                            faceCardId,
                            ...(facePrintingId !== undefined
                              ? { facePrintingId }
                              : {}),
                          }
                        : {}),
                    },
                  });
                }
              }
            } catch {
              // Non-critical: the deck itself is already imported.
            }
          }
          return succeeded({
            deckId: importedDeckId,
            ...(importedCount !== undefined ? { importedCount } : {}),
            ...(totalCount !== undefined ? { totalCount } : {}),
            ...(missingCount !== undefined ? { missingCount } : {}),
            ...(missingNames.length > 0 ? { missingNames } : {}),
          });
        }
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
  const requestedPool = searchParams.get("pool");
  const initialPoolId = draftMode === "open" && identifierSchema.safeParse(requestedPool).success
    ? requestedPool : null;
  const accountGap = useAccountGap();
  const { state: accountState, services } = useAccount();
  const queries = useQueryClient();
  const appearanceOptions = useConnectedAppearanceOptions();
  const accountDefaults = useAccountDefaultSelection();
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
  const labels = useDeckLabels(opened?.revision?.entries ?? [], { metadataFallback: true });
  const [query, setQuery] = useState("");
  const [sent, setSent] = useState("");
  const [colorFilter, setColorFilter] = useState<MtgColorFilterValue>("All");
  const [typeFilter, setTypeFilter] = useState("All");
  const [poolId, setPoolId] = useState<string | null>(null);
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
  const isOpenPlayDeck = isNewDraft
    ? draftMode === "open"
    : opened?.deck.mode === "open";
  const isCollectionDeck = isNewDraft
    ? draftMode === "collection"
    : opened?.deck.mode === "collection";
  const collectionCards = useConnectedCards(isCollectionDeck);
  const matchesUnlimitedBasicQuery =
    sent.length > 0 &&
    UNLIMITED_BASIC_LAND_PRINTINGS.some((entry) =>
      entry.name.toLowerCase().includes(sent.toLowerCase()),
    );
  const found = useCardSearch(isOpenPlayDeck ? sent : "");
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
      poolId,
      owner?.accountId,
      owner?.sessionId,
      sent,
    ],
    enabled: Boolean(
      owner &&
        services &&
        sent.length > 0 &&
        (isOpenPlayDeck || matchesUnlimitedBasicQuery),
    ),
    staleTime: 60_000,
    retry: 1,
    queryFn: async ({ signal }): Promise<CardMetadata[]> => {
      if (!owner || !services) return [];
      const res =
        poolId && isOpenPlayDeck
          ? await services.api.searchPool(
              await ownerBearer(services, owner),
              poolId,
              sent,
              signal,
            )
          : await services.api.searchCardsRich(
              await ownerBearer(services, owner),
              { query: sent, limit: 60, uniqueCards: true },
              signal,
            );
      if (res.status !== "success") {
        throw new Error("Couldn’t search card metadata.");
      }
      return res.data.items;
    },
  });

  const patreonAccount = useQuery({
    queryKey: ["patreon-account-status", owner?.accountId, owner?.sessionId],
    enabled: Boolean(isOpenPlayDeck && owner && services),
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const result = await services.api.patreonAccountStatus(
        await ownerBearer(services, owner),
        signal,
      );
      return result.status === "success" ? result.data : null;
    },
  });

  const hasCustomCardsAccess = Boolean(
    patreonAccount.data?.supporter &&
      ((patreonAccount.data.tier?.rank ?? 0) >= 2 ||
        ["adept", "mage", "archmage", "benefactor"].includes(
          (patreonAccount.data.tier?.name ?? "").trim().toLowerCase(),
        )),
  );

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

  // Resolve authenticated custom card front-face baked image (falling back to art) into ref-counted blob URLs.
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
      const frontBaked = rev.bakedFaces?.find((b) => b.faceIndex === 0);
      const frontArt = rev.art.find((a) => a.faceIndex === 0);
      if (frontBaked) {
        targets.push({
          revisionId: rev.revisionId,
          path: `/v1/custom-cards/revisions/${rev.revisionId}/baked/0`,
        });
      } else if (frontArt?.hasArt) {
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
      const collectorMatch = rev.collectorNote
        ?.trim()
        .match(/^([A-Za-z0-9]{2,8})\s+#(\S+)$/);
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
        printing: collectorMatch
          ? { set: collectorMatch[1]!.toUpperCase(), number: collectorMatch[2]! }
          : null,
      });
    }
    return map;
  }, [isOpenPlayDeck, customVault.data, customArtUrls]);

  // Accumulate seen card metadata across searches so cards added to the deck retain art/cost/legality.
  const seenFactsRef = useRef<Map<string, BuilderCard>>(new Map());
  const richFactsByName = useMemo(() => {
    const map = new Map(seenFactsRef.current);
    if (isCollectionDeck && collectionCards.status === "ready") {
      for (const ownedCard of collectionCards.cards) {
        const primary = ownedCard.printings[0];
        if (!primary) continue;
        const faceUrl = primary.faceUrl ?? "";
        const key = cardKey(ownedCard.name);
        const existing = map.get(key);
        const nextCost =
          ownedCard.cost && ownedCard.cost.length > 0
            ? ownedCard.cost
            : (existing?.cost ?? []);
        const isUb =
          primary.isUniversesBeyond ??
          ownedCard.isUniversesBeyond ??
          existing?.isUniversesBeyond;
        const isGc = ownedCard.isGameChanger ?? existing?.isGameChanger;
        map.set(key, {
          name: ownedCard.name,
          faceUrl: faceUrl || existing?.faceUrl || "",
          artUrl:
            toArtCropUrl(faceUrl) ??
            faceUrl ??
            existing?.artUrl ??
            "",
          cost: nextCost,
          manaValue:
            ownedCard.manaValue != null && ownedCard.manaValue > 0
              ? ownedCard.manaValue
              : (existing?.manaValue ?? ownedCard.manaValue ?? 0),
          type:
            ownedCard.type && ownedCard.type !== "Card"
              ? ownedCard.type
              : (existing?.type ?? ownedCard.type ?? ""),
          rules: ownedCard.rules || existing?.rules || "",
          artist: existing?.artist ?? null,
          colors:
            ownedCard.colors && ownedCard.colors.length > 0
              ? ownedCard.colors
              : (existing?.colors ?? []),
          legality: ownedCard.legality ?? existing?.legality ?? null,
          printing:
            primary.setCode && primary.number
              ? { set: primary.setCode, number: primary.number }
              : (existing?.printing ?? null),
          ...(typeof isUb === "boolean" ? { isUniversesBeyond: isUb } : {}),
          ...(typeof isGc === "boolean" ? { isGameChanger: isGc } : {}),
        });
      }
    }
    for (const meta of deckMetadata.data ?? []) {
      map.set(cardKey(meta.name), builderCardFromMetadata(meta));
    }
    for (const meta of richSearch.data ?? []) {
      map.set(cardKey(meta.name), builderCardFromMetadata(meta));
    }
    for (const facts of customFactsByRevisionId.values()) {
      map.set(cardKey(facts.name), facts);
    }
    seenFactsRef.current = map;
    return map;
  }, [
    deckMetadata.data,
    richSearch.data,
    isCollectionDeck,
    collectionCards,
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
    if (isCollectionDeck) {
      if (q.length === 0) return [];
      const ownedCards =
        collectionCards.status === "ready" ? collectionCards.cards : [];
      const seenDefinitions = new Set<string>();
      const ownedMatches = ownedCards.flatMap((ownedCard) => {
        const primary = ownedCard.printings[0];
        if (!primary) return [];
        if (!ownedCard.name.toLowerCase().includes(q)) return [];
        seenDefinitions.add(ownedCard.id);
        const faceUrl = primary.faceUrl ?? "";
        const facts: BuilderCard = {
          name: ownedCard.name,
          faceUrl,
          artUrl: toArtCropUrl(faceUrl) ?? faceUrl,
          cost: ownedCard.cost ?? [],
          manaValue: ownedCard.manaValue ?? 0,
          type: ownedCard.type ?? "",
          rules: ownedCard.rules ?? "",
          artist: null,
          colors: ownedCard.colors ?? [],
          legality: ownedCard.legality,
          printing:
            primary.setCode && primary.number
              ? { set: primary.setCode, number: primary.number }
              : null,
          finish: primary.finish ?? null,
          layout: primary.layout ?? null,
          ...((primary.isUniversesBeyond ?? ownedCard.isUniversesBeyond) != null
            ? {
                isUniversesBeyond:
                  primary.isUniversesBeyond ?? ownedCard.isUniversesBeyond,
              }
            : {}),
          ...(ownedCard.isGameChanger != null
            ? { isGameChanger: ownedCard.isGameChanger }
            : {}),
        };
        if (
          isExcludedCatalogueCard({
            layout: primary.layout,
            typeLine: ownedCard.type,
          }) ||
          (activeFormatName && !isCardLegalInFormat(facts, activeFormatName)) ||
          !matchesBuilderColorFilter(facts, colorFilter) ||
          !matchesBuilderTypeFilter(facts, typeFilter)
        ) {
          return [];
        }
        return [
          {
            name: ownedCard.name,
            card: {
              definitionId: ownedCard.id,
              printingId: primary.id,
            },
            facts,
          },
        ];
      });

      const unlimitedBasicMatches = matchesUnlimitedBasicQuery
        ? (richSearch.data ?? [])
            .filter((meta) => {
              if (seenDefinitions.has(meta.definitionId)) return false;
              const collectorNumber =
                parseCardCharacteristics(meta).collectorNumber;
              if (
                !isUnlimitedBasicLandPrinting({
                  setCode: meta.setCode,
                  collectorNumber,
                  finish: "nonfoil",
                })
              ) {
                return false;
              }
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
        : [];

      return [...ownedMatches, ...unlimitedBasicMatches];
    }

    const customMatches =
      isOpenPlayDeck && q.length > 0
        ? (customVault.data ?? [])
            .filter((card) => {
              if (!card.currentRevision.stage2Playable) return false;
              const nameMatch = card.currentRevision.name
                .toLowerCase()
                .includes(q);
              const setMatch = Boolean(
                card.currentRevision.collectorNote
                  ?.toLowerCase()
                  .includes(q),
              );
              if (!nameMatch && !setMatch) return false;
              const facts = customFactsByRevisionId.get(
                card.currentRevision.revisionId,
              );
              if (!facts) return true;
              return (
                matchesBuilderColorFilter(facts, colorFilter) &&
                matchesBuilderTypeFilter(facts, typeFilter)
              );
            })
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
      poolId || richItems.length > 0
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
                !isExcludedCatalogueCard({
                  layout: entry.facts.layout,
                  typeLine: entry.facts.type,
                }) &&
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
                (!isExcludedCatalogueCard({
                  layout: entry.facts.layout,
                  typeLine: entry.facts.type,
                }) &&
                  (!activeFormatName ||
                    isCardLegalInFormat(entry.facts, activeFormatName)) &&
                  matchesBuilderColorFilter(entry.facts, colorFilter) &&
                  matchesBuilderTypeFilter(entry.facts, typeFilter)),
            );
    return poolId ? officialMatches : [...customMatches, ...officialMatches];
  }, [
    poolId,
    isCollectionDeck,
    collectionCards,
    matchesUnlimitedBasicQuery,
    found.data,
    richSearch.data,
    richFactsByName,
    activeFormatName,
    colorFilter,
    typeFilter,
    isOpenPlayDeck,
    hasCustomCardsAccess,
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

  const searchState: "idle" | "loading" | "ready" | "failed" = !hasSearchQuery
    ? isOpenPlayDeck && results.length > 0
      ? "ready"
      : "idle"
    : isCollectionDeck
      ? sent !== trimmedQuery ||
        collectionCards.status === "loading" ||
        (matchesUnlimitedBasicQuery && richSearch.isPending)
        ? "loading"
        : collectionCards.status === "unavailable"
          ? "failed"
          : "ready"
      : poolId
        ? sent !== trimmedQuery || richSearch.isPending
          ? "loading"
          : richSearch.isError
            ? "failed"
            : "ready"
        : found.isError && richSearch.isError
          ? "failed"
          : sent !== trimmedQuery ||
              (richSearch.isPending && found.isPending) ||
              (!richSearch.data?.length && found.isPending)
            ? "loading"
            : !richSearch.data?.length && found.isError
              ? "failed"
              : "ready";

  const stableShowsOnBox = useCallback(() => true, []);
  const stableFacts = useCallback(
    (name: string) => richFactsByName.get(cardKey(name)),
    [richFactsByName],
  );
  const stableLegality = useMemo(
    () =>
      richFactsByName.size > 0
        ? (name: string, format: { name: string }) => {
            const key = cardKey(name);
            if (isOpenPlayDeck && customNameKeys.has(key)) return "legal" as const;
            const card = richFactsByName.get(key);
            const verdict = lookupFormatLegality(card?.legality, format.name);
            // Only explicitly ineligible cards are blocked; unindexed cards are verified server-side.
            return verdict === "not-legal" ? ("not-legal" as const) : ("legal" as const);
          }
        : null,
    [richFactsByName, isOpenPlayDeck, customNameKeys],
  );

  if (accountGap) return { status: accountGap };
  if (isNewDraft) {
    if (formatGap) return { status: formatGap };
    const commanderFormatId = formats.find(
      (choice) => choice.name.toLowerCase() === "commander",
    )?.id;
    const initialFormatId =
      formats.find((choice) => choice.id === requestedFormatId)?.id ??
      commanderFormatId ??
      formats[0]?.id;
    if (!initialFormatId || accountDefaults.isPending) return { status: "loading" };
    return {
      status: "ready",
      deck: {
        id: "new",
        name: "Untitled",
        formatId: initialFormatId,
        poolId: initialPoolId,
        mode: draftMode,
        lines: [],
        printings: [],
        appearance: accountDefaults.defaults,
        faceCard: null,
      },
      formats,
      appearanceOptions,
      canChooseFaceCard: true,
      showsOnBox: stableShowsOnBox,
      facts: stableFacts,
      legality: stableLegality,
      printingOf: () => null,
      search: {
        query,
        setQuery,
        setFormat: setActiveFormatName,
        setPoolId,
        filters: {
          color: colorFilter,
          setColor: setColorFilter,
          type: typeFilter,
          setType: setTypeFilter,
        },
        state: searchState,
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
        if (
          entries.customEntries.length > 0 &&
          patreonAccount.isFetched &&
          !hasCustomCardsAccess
        ) {
          return failed(refusalMessage({ supporter: "supporter_required" }));
        }
        const created = await submit(createDraftDeck, {
          kind: "create",
          command: {
            name: draft.name.trim() || "Untitled",
            mode: draftMode,
            formatId: draft.poolId ?? draft.formatId,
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
              formatId: draft.poolId ?? draft.formatId,
              appearance: appearanceForSettings(chosen, held.appearance),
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
                // Only clean up the brand-new shell on a definitive server refusal
                // (e.g. 403 supporter_required) AND only after confirming it is still
                // empty. Never delete on transport/timeout `error` where the server
                // may have committed the save.
                if (saveRes.status === "fail") {
                  const verify = await services.api
                    .deck(bearer, newDeckId)
                    .catch(() => null);
                  const stillEmpty =
                    verify?.status === "success" &&
                    (verify.data.revision === null ||
                      (verify.data.revision.entries.length === 0 &&
                        verify.data.revision.customEntries.length === 0));
                  if (stillEmpty) {
                    await services.api
                      .deleteDeck(bearer, newDeckId, crypto.randomUUID())
                      .catch(() => undefined);
                  }
                }
                await queries.invalidateQueries({
                  queryKey: ["deck-library", owner.accountId],
                });
                return failed(
                  saveRes.status === "fail"
                    ? refusalMessage(saveRes.data)
                    : "Couldn’t save deck cards.",
                );
              }
            }
            const faceLine =
              draft.lines.find(
                (line) =>
                  line.name === draft.faceCard &&
                  (line.card?.printingId ?? null) ===
                    (draft.facePrintingId ?? null),
              ) ?? draft.lines.find((line) => line.name === draft.faceCard);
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
                    ? {
                        faceCardId: faceLine.card.definitionId,
                        ...(faceLine.card.printingId
                          ? { facePrintingId: faceLine.card.printingId }
                          : {}),
                      }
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
          void navigate(`/decks/${newDeckId}`, {
            replace: true,
            state: { savedDraftDeckId: newDeckId },
          });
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
  if ((owned.isError && !opened) || (labels.isError && !labels.data)) {
    return {
      status: "unavailable",
      retry: () => {
        void owned.refetch();
        void labels.refetch();
      },
    };
  }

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
  const currentFacePrintingId =
    opened.deck.faceCard?.kind === "official"
      ? (opened.deck.faceCard.printingId ?? null)
      : null;
  return {
    status: "ready",
    deck: {
      id: opened.deck.id,
      revisionId: opened.deck.currentRevisionId,
      name: opened.deck.name,
      formatId: opened.deck.format.id,
      poolId: opened.deck.cardPool?.id ?? null,
      mode: opened.deck.mode,
      lines,
      printings: names.printings,
      appearance: resolveDefaultSelection(
        opened.deck.appearance,
        appearanceOptions.items.items,
        accountDefaults.wearDefaults,
        accountDefaults.playmatEffectDefault,
      ),
      faceCard: currentFaceName,
      facePrintingId: currentFacePrintingId,
    },
    formats,
    appearanceOptions,
    canChooseFaceCard: true,
    // Every published printing carries its official art.
    showsOnBox: stableShowsOnBox,
    facts: stableFacts,
    legality: stableLegality,
    printingOf: (line) => printingLabel(line, names),
    search: {
      query,
      setQuery,
      setFormat: setActiveFormatName,
      setPoolId,
      filters: {
        color: colorFilter,
        setColor: setColorFilter,
        type: typeFilter,
        setType: setTypeFilter,
      },
      state: searchState,
      results,
    },
    hasCardsFailed: found.isError,
    serverBracketBadge: serverBracket.data ?? null,
    save: async (draft) => {
      /** What the server holds, refreshed after each step of this save. */
      let current = basis;
      const priorSettings = await settlePriorAttempt(
        changeSettings,
        "settings",
      );
      if (priorSettings.status === "fail") return priorSettings;
      let settingsJournalOverride: DeckJournal | null | undefined =
        priorSettings.expected;
      if (priorSettings.priorAccepted) {
        current = (await rebase()) ?? current;
      }

      const held = settingsOf(current.deck);
      const chosen = draft.appearance ? appearanceOf(draft.appearance) : null;
      const wanted = {
        ...held,
        name: draft.name.trim(),
        formatId: draft.poolId ?? draft.formatId,
        appearance: appearanceForSettings(chosen, held.appearance),
      };
      if (
        wanted.name !== held.name ||
        wanted.formatId !== held.formatId ||
        !sameAppearance(wanted.appearance, held.appearance)
      ) {
        const changed = await submit(
          changeSettings,
          {
            kind: "settings",
            command: { deckId: id, expected: held, settings: wanted },
          },
          settingsJournalOverride,
        );
        if (changed.status === "fail") return changed;
        settingsJournalOverride = changed.journal;
        // The name and format are saved even if the cards are then refused.
        current = (await rebase()) ?? current;
      }

      const priorCards = await settlePriorAttempt(saveCards, "save");
      if (priorCards.status === "fail") return priorCards;
      if (priorCards.priorAccepted) {
        current = (await rebase()) ?? current;
      }
      // Entries in a section the builder does not show are saved back as the server holds them.
      const mapped = linesFrom(current, names, customNames);
      const entries = entriesFrom(draft.lines, mapped.kept, mapped.keptCustom);
      if (entries.status === "fail")
        return failed(`Couldn’t match ${entries.name}. Remove it, then save.`);
      if (
        entries.customEntries.length > 0 &&
        patreonAccount.isFetched &&
        !hasCustomCardsAccess
      ) {
        return failed(refusalMessage({ supporter: "supporter_required" }));
      }
      if (
        !sameEntries(entries.entries, current.revision?.entries ?? []) ||
        !sameCustomEntries(
          entries.customEntries,
          current.revision?.customEntries ?? [],
        )
      ) {
        const saved = await submit(
          saveCards,
          {
            kind: "save",
            command: {
              deckId: id,
              expectedRevisionId: current.deck.currentRevisionId,
              entries: entries.entries,
              ...(entries.customEntries.length > 0
                ? { customEntries: entries.customEntries }
                : {}),
            },
          },
          priorCards.expected,
        );
        if (saved.status === "fail") return saved;
        current = (await rebase()) ?? current;
      }
      // The face card is set last, once the cards it names are saved.
      const faceLine =
        draft.lines.find(
          (line) =>
            line.name === draft.faceCard &&
            (line.card?.printingId ?? null) === (draft.facePrintingId ?? null),
        ) ?? draft.lines.find((line) => line.name === draft.faceCard);
      const currentOfficialFaceId =
        current.deck.faceCard?.kind === "official"
          ? current.deck.faceCard.definitionId
          : null;
      const currentOfficialFacePrintingId =
        current.deck.faceCard?.kind === "official"
          ? (current.deck.faceCard.printingId ?? null)
          : null;
      const currentCustomFaceId =
        current.deck.faceCard?.kind === "custom"
          ? current.deck.faceCard.customCardRevisionId
          : null;
      if (
        faceLine?.card &&
        (faceLine.card.definitionId !== currentOfficialFaceId ||
          (faceLine.card.printingId ?? null) !== currentOfficialFacePrintingId)
      ) {
        const expected = settingsOf(current.deck);
        const faced = await submit(
          changeSettings,
          {
            kind: "settings",
            command: {
              deckId: id,
              expected,
              settings: {
                ...expected,
                faceCardId: faceLine.card.definitionId,
                ...(faceLine.card.printingId
                  ? { facePrintingId: faceLine.card.printingId }
                  : {}),
              },
            },
          },
          settingsJournalOverride,
        );
        if (faced.status === "fail") return faced;
        const nextArtUrl =
          richFactsByName.get(cardKey(faceLine.name))?.artUrl ?? null;
        if (nextArtUrl) {
          const cropped = toArtCropUrl(nextArtUrl);
          if (cropped) {
            const preload = new Image();
            preload.src = cropped;
          }
          queries.setQueriesData(
            { queryKey: ["deck-library"] },
            (
              existing:
                | {
                    pages: Array<{
                      items: Array<Record<string, unknown>>;
                    }>;
                  }
                | undefined,
            ) => {
              if (!existing?.pages) return existing;
              return {
                ...existing,
                pages: existing.pages.map((page) => ({
                  ...page,
                  items: page.items.map((item) =>
                    item.id === id
                      ? {
                          ...item,
                          faceCard: {
                            kind: "official",
                            definitionId: faceLine.card!.definitionId,
                            artUrl: nextArtUrl,
                          },
                        }
                      : item,
                  ),
                })),
              };
            },
          );
        }
        const rebased = await rebase();
        if (rebased?.deck.faceCard) {
          queries.setQueriesData(
            { queryKey: ["deck-library"] },
            (
              existing:
                | {
                    pages: Array<{
                      items: Array<Record<string, unknown>>;
                    }>;
                  }
                | undefined,
            ) => {
              if (!existing?.pages) return existing;
              return {
                ...existing,
                pages: existing.pages.map((page) => ({
                  ...page,
                  items: page.items.map((item) =>
                    item.id === id
                      ? { ...item, faceCard: rebased.deck.faceCard }
                      : item,
                  ),
                })),
              };
            },
          );
        }
      } else if (
        faceLine?.customCardRevisionId &&
        faceLine.customCardRevisionId !== currentCustomFaceId
      ) {
        const expected = settingsOf(current.deck);
        const faced = await submit(
          changeSettings,
          {
            kind: "settings",
            command: {
              deckId: id,
              expected,
              settings: {
                ...expected,
                faceCustomCardRevisionId: faceLine.customCardRevisionId,
              },
            },
          },
          settingsJournalOverride,
        );
        if (faced.status === "fail") return faced;
        queries.setQueriesData(
          { queryKey: ["deck-library"] },
          (
            existing:
              | {
                  pages: Array<{
                    items: Array<Record<string, unknown>>;
                  }>;
                }
              | undefined,
          ) => {
            if (!existing?.pages) return existing;
            return {
              ...existing,
              pages: existing.pages.map((page) => ({
                ...page,
                items: page.items.map((item) =>
                  item.id === id
                    ? {
                        ...item,
                        faceCard: {
                          kind: "custom",
                          customCardRevisionId: faceLine.customCardRevisionId,
                        },
                      }
                    : item,
                ),
              })),
            };
          },
        );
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
