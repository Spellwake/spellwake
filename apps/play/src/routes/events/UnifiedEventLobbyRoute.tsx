import { Suspense, lazy, useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { lobbyDeck, tableIntro } from "../../match/table-intro";
import { publicLineup, tableLineup } from "../../match/table-lineup";
import { useAtomValue, useSetAtom } from "jotai";
import { Navigate, useLocation, useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { parseAsString, useQueryState } from "nuqs";
import type { ManaColor } from "@spellwake/deck-box";
import type { ActiveMatchSummary, EventPlayMode, EventVisibility } from "@spellwake/application-contracts";
import {
  ActionButton,
  ConfirmationDialog,
  EmptyState,
  LoadingState,
  toast,
} from "@spellwake/ui";
import { displayedOpening, launchRoll, lobbyOpening } from "../../match/opening-roll";
import { StageEmpty } from "../../components/StageEmpty";
import { deckIssuesCacheAtom } from "../../atoms/deck-shelf";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useAccountSummary, useDeckLibrary } from "../../data/account";
import { useActiveSession } from "../../data/active-session";
import { isTableUnavailable } from "../../data/application-api";
import { readTableInvite } from "../../data/table-invite";
import { filterFormatsByScope } from "../../data/formats";
import { scryfallImage, toArtCropUrl } from "../../data/scryfall-images";
import {
  formatPrintingTreatmentTags,
  resolveBackFaceUrl,
} from "../../cosmetics/card-foils";
import type {
  FormatOption,
  HostPrizeAssetOption,
  HostTablePayload,
  LimitedCubeOption,
  LimitedPackOption,
  TableProfileOption,
} from "./HostTableDialog";
import type { JoinTableConfirmPayload } from "./JoinTableDialog";
import { loadWithRetry, preloadRouteChunk, routeLoaders } from "../route-preload";
import { matchPath } from "./event-paths";
import { blocksReadiness, eventPollMs, lobbyRefreshMs, startAfterCountdown } from "./lobby-countdown";
import {
  extractDeckRejectionMessage,
  resolveLobbyDeckIssue,
  useLobbyDeckReadiness,
  type LobbyDeckCandidate,
} from "./lobby-deck-readiness";
import { followLaunch, launchRead, releaseFailedVote } from "./lobby-launch";
import type { LobbyDeckOption } from "./TableLobbyView";
import { TablesBrowserPage } from "./TablesBrowserPage";
import { isMissingTable, removeUnavailableTable, unavailableTableToast } from "./table-directory";

const EMPTY_FORMATS: FormatOption[] = [];
const EMPTY_PROFILES: TableProfileOption[] = [];
const EMPTY_PACKS: LimitedPackOption[] = [];
const EMPTY_HOST_PRIZE_ASSETS: HostPrizeAssetOption[] = [];
const EMPTY_CUBES: LimitedCubeOption[] = [];

const LazyHostTableDialog = lazy(
  loadWithRetry(() =>
    import("./HostTableDialog").then((m) => ({ default: m.HostTableDialog })),
  ),
);
const LazyJoinTableDialog = lazy(
  loadWithRetry(() =>
    import("./JoinTableDialog").then((m) => ({ default: m.JoinTableDialog })),
  ),
);
const LazyTableLobbyView = lazy(
  loadWithRetry(() =>
    import("./TableLobbyView").then((m) => ({ default: m.TableLobbyView })),
  ),
);
import {
  filterDirectoryTables,
  gameModeErrorMessage,
  parseChatMessage,
  parseLentDeck,
  parseParticipant,
  parsePrizeSlot,
  parseTableSummary,
  type TableChatMessage,
  type TableLentDeck,
  type TableParticipantPreview,
  type TablePrizeSlot,
  type TableSummary,
} from "./tables-types";

class EventAccessRefusedError extends Error {
  constructor() {
    super("Table access refused.");
    this.name = "EventAccessRefusedError";
  }
}

function invitationBlockedCopy(
  state: "full" | "friends_only" | "private" | null | undefined,
): { title: string; illustration: "players" | "tables" } {
  if (state === "friends_only") {
    return {
      title: "This table is for friends of the host",
      illustration: "players",
    };
  }
  if (state === "private") {
    return {
      title: "This table is private",
      illustration: "tables",
    };
  }
  if (state === "full") {
    return {
      title: "This table is full",
      illustration: "tables",
    };
  }
  return {
    title: "This table is no longer available",
    illustration: "tables",
  };
}

import { friendlyFailMessage } from "../../lib/friendly-errors";

function extractFailMessage(
  res: { status: string; data?: unknown; message?: string },
  fallback: string,
): string {
  if (res.status === "fail") {
    return friendlyFailMessage(res.data, fallback);
  }
  if (res.status === "error" && typeof res.message === "string" && res.message.trim()) {
    return res.message;
  }
  return fallback;
}

export function UnifiedEventLobbyRoute({
  mode,
}: {
  mode?: EventPlayMode;
}): ReactElement {
  const { eventId } = useParams();
  const location = useLocation();
  const invitation = readTableInvite(location);
  const navigate = useNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const { state, services } = useAccount();
  const queryClient = useQueryClient();
  const carryLineup = useSetAtom(tableLineup);
  const setIntro = useSetAtom(tableIntro);
  const [failedLaunch, setFailedLaunch] = useState<{ id: string; deadline: string | null } | null>(null);

  const hostParam = searchParams.get("host") === "1";
  const hostFormatParam = searchParams.get("format");
  const hostPoolParam = searchParams.get("pool");
  const hostDeckParam = searchParams.get("deck");
  const hostCubeParam = searchParams.get("cube");
  const [hostPoolId, setHostPoolId] = useState(hostParam ? hostPoolParam : null);
  const [hostDeckId, setHostDeckId] = useState<string | null>(
    hostParam ? hostDeckParam : null,
  );
  const [hostDialogOpen, setHostDialogOpen] = useState(
    hostParam || Boolean(hostCubeParam),
  );
  const [hostInitialFormat, setHostInitialFormat] = useState<string | null>(
    hostParam ? hostFormatParam : null,
  );
  const [hostInitialCubeId, setHostInitialCubeId] = useState<string | null>(
    hostCubeParam,
  );
  useEffect(() => {
    if (!hostParam && !hostCubeParam) return;
    setHostPoolId(hostParam ? hostPoolParam : null);
    if (hostParam) {
      setHostInitialFormat(hostFormatParam);
      if (hostDeckParam) {
        setHostDeckId(hostDeckParam);
      }
      setHostInitialCubeId(null);
    } else if (hostCubeParam) {
      setHostInitialFormat(null);
      setHostDeckId(null);
      setHostInitialCubeId(hostCubeParam);
    }
    setHostDialogOpen(true);
    const next = new URLSearchParams(searchParams);
    next.delete("host");
    next.delete("format");
    next.delete("deck");
    next.delete("pool");
    next.delete("cube");
    setSearchParams(next, { replace: true });
  }, [hostParam, hostFormatParam, hostPoolParam, hostDeckParam, hostCubeParam, searchParams, setSearchParams]);
  const [selectedId, setSelectedId] = useQueryState(
    "table",
    parseAsString.withOptions({ history: "replace" }),
  );
  const [joinTargetId, setJoinTargetId] = useState<string | null>(null);
  const [submittingHost, setSubmittingHost] = useState(false);
  const [joiningId, setJoiningId] = useState<string | null>(null);
  const [leavingId, setLeavingId] = useState<string | null>(null);
  const [leaveConfirmTarget, setLeaveConfirmTarget] =
    useState<TableSummary | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const busyActionRef = useRef<string | null>(null);
  const [admissionIssue, setAdmissionIssue] = useState<string | null>(null);
  const [rejectedDeckIssues, setRejectedDeckIssues] = useState<
    Record<string, string>
  >({});
  const [sendingMessage, setSendingMessage] = useState(false);
  const launchRef = useRef<AbortController | null>(null);
  const enteringMatch = useRef<string | null>(null);
  const readiness = useRef<{ next: boolean; controller: AbortController } | null>(null);
  const [readyIntent, setReadyIntent] = useState<boolean | null>(null);
  useEffect(
    () => () => {
      launchRef.current?.abort();
      launchRef.current = null;
      enteringMatch.current = null;
      readiness.current?.controller.abort();
      readiness.current = null;
      busyActionRef.current = null;
      setReadyIntent(null);
      setAdmissionIssue(null);
      setRejectedDeckIssues({});
      setBusyAction(null);
    },
    [eventId, state.status === "ready" ? state.session.accountId : null],
  );

  const modeParam = searchParams.get("mode");
  const activeMode: EventPlayMode =
    mode ?? (modeParam === "open" ? "open" : "collection");
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const canQueryLive = Boolean(owner && services);
  const detailKey = ["event-detail", eventId ?? "none", owner?.accountId ?? "anon"];
  const eventDetailQuery = useQuery({
    queryKey: detailKey,
    enabled: canQueryLive && Boolean(eventId) && !invitation,
    retry: false,
    queryFn: async ({ signal }) => {
      if (!eventId || !owner || !services) return null;
      const token = await ownerBearer(services, owner);
      const res = await services.api.readEventDetail(token, eventId, signal);
      // Preserve a mounted lobby (including unsent chat) during a failed poll.
      // Rate-limit 429s return `{ status: "fail", data: { rate: "limited" } }`;
      // treat them as transient errors rather than access refusals so the lobby
      // stays mounted and backs off instead of tearing down to fallback preview.
      if (res.status === "fail" && "rate" in res.data) {
        throw new Error("Rate limited");
      }
      if (res.status === "fail" || isTableUnavailable(res)) {
        throw new EventAccessRefusedError();
      }
      if (res.status !== "success")
        throw new Error("Couldn’t load this table.");
      return res.data;
    },
    refetchInterval: (query) => {
      if (query.state.error instanceof EventAccessRefusedError) return false;
      const data = query.state.data;
      return eventPollMs(query.state, lobbyRefreshMs(data?.event, data?.participants ?? [], owner?.accountId));
    },
  });

  // Unseated guests cannot read private lobby details. Resolve the invitation
  // directly for `#join`/`#invite=` links, and also fall back to it when a raw
  // `/events/:eventId` link is refused so guests see a clear reason or Join dialog.
  const fallbackInvite =
    !invitation &&
    eventId &&
    eventDetailQuery.error instanceof EventAccessRefusedError
      ? { eventId, inviteCode: null }
      : null;
  const activeInvite = invitation ?? fallbackInvite;
  const previewQuery = useQuery({
    queryKey: [
      "event-invite-preview",
      eventId,
      activeInvite?.inviteCode ?? "none",
      owner?.sessionId,
      location.key,
    ],
    enabled: canQueryLive && Boolean(activeInvite),
    gcTime: 0,
    retry: 1,
    queryFn: ({ signal }) => {
      if (!services || !activeInvite) throw new Error("Missing invitation.");
      return services.tableInvites.preview(activeInvite, signal);
    },
  });
  const preview = previewQuery.data;
  const inviteTable = useMemo(
    () => preview?.state === "available" ? parseTableSummary(preview.event) : null,
    [preview],
  );

  const formatsQuery = useQuery({
    queryKey: ["table-formats", owner?.accountId ?? "anon"],
    enabled: canQueryLive,
    staleTime: 5 * 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.formats(token, null, signal);
      if (res.status !== "success") {
        throw new Error("Couldn’t load formats.");
      }
      return filterFormatsByScope(res.data.items, "constructed").map((f) => ({
        id: f.id,
        name: f.name,
      }));
    },
  });

  const profilesQuery = useQuery({
    queryKey: ["table-profiles", owner?.accountId ?? "anon"],
    enabled: canQueryLive,
    staleTime: 5 * 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !owner.accountId) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.tableProfiles(
        token,
        owner.accountId,
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Couldn’t load game modes.");
      }
      return res.data.items.map((p): TableProfileOption => {
        const parsedMin = Number(p.minimumSeats);
        const parsedMax = Number(p.seatCapacity);
        return {
          id: p.id,
          key: p.key,
          minSeats: Number.isFinite(parsedMin) ? parsedMin : 0,
          maxSeats: Number.isFinite(parsedMax) ? parsedMax : 0,
          hasMatchmaking: p.hasMatchmaking,
        };
      });
    },
  });

  const supplyPacksQuery = useQuery({
    queryKey: ["host-table-packs", owner?.accountId ?? "anon"],
    enabled: canQueryLive && (hostDialogOpen || joinTargetId !== null || Boolean(inviteTable)),
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) {
        return {
          packs: [] as LimitedPackOption[],
          hostAssets: [] as HostPrizeAssetOption[],
        };
      }
      const token = await ownerBearer(services, owner);
      const [shopRes, invRes] = await Promise.all([
        services.api.supplyShop(token, undefined, signal),
        services.api.inventory(token, null, signal),
      ]);
      if (shopRes.status !== "success") {
        throw new Error("Couldn’t load Supply packs.");
      }
      const ownedByProductId = new Map<string, number>();
      const hostAssets: HostPrizeAssetOption[] = [];
      const cardAssetItems: Array<{
        assetDefinitionId: string;
        printingId: string;
        availableQuantity: number;
      }> = [];
      if (invRes.status === "success") {
        for (const item of invRes.data.items) {
          const avail = Number(item.available) || 0;
          if (avail <= 0) continue;
          if (item.asset.kind === "sealed_product") {
            ownedByProductId.set(item.asset.sealedProductId, avail);
            hostAssets.push({
              assetDefinitionId: item.assetId,
              label: item.asset.title ?? "",
              availableQuantity: avail,
              setCode: item.asset.setCode ?? null,
              assetKind: "sealed_product",
            });
          } else if (item.asset.kind === "card") {
            cardAssetItems.push({
              assetDefinitionId: item.assetId,
              printingId: item.asset.printingId,
              availableQuantity: avail,
            });
          }
        }
      }
      if (cardAssetItems.length > 0) {
        const printingIds = Array.from(
          new Set(cardAssetItems.map((c) => c.printingId)),
        ).slice(0, 120);
        const catRes = await services.api.catalogue(
          token,
          { definitionIds: [], printingIds },
          signal,
        );
        if (catRes.status === "success") {
          const defIds = Array.from(
            new Set(catRes.data.printings.map((p) => p.definitionId)),
          );
          const defRes =
            defIds.length > 0
              ? await services.api.catalogue(
                  token,
                  { definitionIds: defIds, printingIds: [] },
                  signal,
                )
              : null;
          const defNameById = new Map<string, string>();
          const defTypeLineById = new Map<string, string>();
          if (defRes?.status === "success") {
            for (const d of defRes.data.cards) {
              defNameById.set(d.id, d.name);
              if (d.typeLine) defTypeLineById.set(d.id, d.typeLine);
            }
          }
          const printingById = new Map(
            catRes.data.printings.map((p) => [p.id, p]),
          );
          for (const c of cardAssetItems) {
            const p = printingById.get(c.printingId);
            if (!p) continue;
            const name = defNameById.get(p.definitionId);
            if (!name) continue;
            const setCode = p.set.code?.toUpperCase() ?? null;
            const treatmentTags = formatPrintingTreatmentTags({
              finish: p.finish,
              promoTypes: p.promoTypes ?? null,
              frameEffects: p.frameEffects ?? null,
              borderColor: p.borderColor ?? null,
              fullArt: p.fullArt ?? null,
            });
            const faceUrl = p.externalPrintingRef
              ? scryfallImage(p.externalPrintingRef, "normal")
              : null;
            const backUrl = resolveBackFaceUrl({
              backImageRef: p.backImageRef ?? null,
              externalPrintingRef: p.externalPrintingRef ?? null,
              layout: p.layout ?? null,
              imageUrl: faceUrl,
            });
            hostAssets.push({
              assetDefinitionId: c.assetDefinitionId,
              label: name,
              ...(treatmentTags.length > 0 ? { treatmentTags } : {}),
              availableQuantity: c.availableQuantity,
              setCode,
              assetKind: "card",
              faceUrl,
              backUrl,
              finish: p.finish,
              collectorNumber: p.collectorNumber ?? null,
              layout: p.layout ?? null,
              typeLine: defTypeLineById.get(p.definitionId) ?? null,
              promoTypes: p.promoTypes ?? null,
              frameEffects: p.frameEffects ?? null,
              borderColor: p.borderColor ?? null,
              fullArt: Boolean(p.fullArt),
              squareCorners: Boolean(p.squareCorners),
            });
          }
        }
      }
      const items: LimitedPackOption[] = [];
      for (const pool of shopRes.data.pools) {
        for (const prod of pool.products) {
          const isBoosterPack =
            prod.physicalModelKind === "booster_pack" &&
            prod.packEquivalentUnits === 1 &&
            !/\bsample\b/i.test(prod.title);
          const isSixPackSealedKit =
            (prod.productLine === "prerelease_pack" ||
              prod.productLine === "tournament_pack") &&
            prod.packEquivalentUnits === 6;
          const entryEligibility: LimitedPackOption["entryEligibility"] =
            isBoosterPack
              ? "draft_and_sealed"
              : isSixPackSealedKit
                ? "sealed_only"
                : "prize_only";
          const unitCoins =
            Number(prod.unitQuoteCoins ?? prod.basePriceCoins) || 0;
          items.push({
            id: prod.id,
            poolId: pool.poolId,
            setCode: pool.setCode,
            setName: pool.setName ?? null,
            title: prod.title,
            unitCoins,
            availableQuantity: prod.availableQuantity,
            ownedQuantity: ownedByProductId.get(prod.id) ?? 0,
            packEquivalent: isSixPackSealedKit ? 6 : 1,
            entryEligibility,
          });
        }
      }
      return {
        packs: items.sort((a, b) => a.title.localeCompare(b.title)),
        hostAssets: hostAssets.sort((a, b) => a.label.localeCompare(b.label)),
      };
    },
  });

  const cubesQuery = useQuery({
    queryKey: ["host-table-cubes", activeMode, owner?.accountId ?? "anon"],
    enabled: canQueryLive && hostDialogOpen,
    staleTime: 30_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.listCubes(token, activeMode, signal);
      if (res.status !== "success") return [];
      return res.data.cubes
        .filter((c) => Boolean(c.currentRevisionId))
        .map((c): LimitedCubeOption => ({
          id: c.id,
          revisionId: c.currentRevisionId ?? "",
          name: c.name,
          cardCount: c.cardCount,
          isCommanderCube: c.isCommanderCube,
          faceArtUrl: c.faceArtUrl
            ? (toArtCropUrl(c.faceArtUrl) ?? c.faceArtUrl)
            : null,
        }));
    },
  });

  // Deck selection and lending happen only after the viewer is seated.
  const needsDeckPages = Boolean(eventId && !activeInvite);
  const deckLibraryQuery = useDeckLibrary(needsDeckPages);
  const { fetchNextPage, hasNextPage, isFetching, isFetchNextPageError } =
    deckLibraryQuery;
  useEffect(() => {
    if (needsDeckPages && hasNextPage && !isFetching && !isFetchNextPageError) {
      void fetchNextPage();
    }
  }, [needsDeckPages, fetchNextPage, hasNextPage, isFetching, isFetchNextPageError]);
  const deckIssuesCache = useAtomValue(deckIssuesCacheAtom);
  const { data: accountSummary } = useAccountSummary();
  const tradeRestricted = accountSummary?.tradeRestricted === true;

  const activeSessionQuery = useActiveSession(canQueryLive && !eventId);

  const tablesListQuery = useQuery({
    queryKey: ["tables-directory", activeMode, owner?.accountId ?? "anon"],
    enabled: canQueryLive && !eventId,
    refetchInterval: 20_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.listEvents(
        token,
        { playMode: activeMode, state: "lobby", limit: 75 },
        signal,
      );
      if (res.status !== "success") {
        throw new Error(extractFailMessage(res, "Couldn’t load tables."));
      }
      return filterDirectoryTables(res.data.events.map(parseTableSummary));
    },
  });

  const tables = tablesListQuery.data ?? [];
  const joinTarget = tables.find((table) => table.id === joinTargetId);
  const browsing = !eventId && canQueryLive;
  // Let the pending action own its result if a directory poll wins the race.
  const missingSelection = browsing && selectedId !== joiningId &&
    selectedId !== leavingId && isMissingTable(tablesListQuery, selectedId);
  const missingDialog = browsing && joinTargetId !== joiningId &&
    isMissingTable(tablesListQuery, joinTargetId);
  useEffect(() => {
    if (!missingSelection && !missingDialog) return;
    if (missingSelection) void setSelectedId(null);
    if (missingDialog) setJoinTargetId(null);
    toast.error(...unavailableTableToast);
  }, [missingSelection, missingDialog, setSelectedId]);

  const formatOptions: FormatOption[] = formatsQuery.data ?? EMPTY_FORMATS;
  const resolvedProfiles: TableProfileOption[] =
    profilesQuery.data ?? EMPTY_PROFILES;
  const resolvedPacks: LimitedPackOption[] =
    supplyPacksQuery.data?.packs ?? EMPTY_PACKS;
  const resolvedHostPrizeAssets: HostPrizeAssetOption[] =
    supplyPacksQuery.data?.hostAssets ?? EMPTY_HOST_PRIZE_ASSETS;
  const resolvedCubes: LimitedCubeOption[] = cubesQuery.data ?? EMPTY_CUBES;

  const formatNameById = useMemo(() => {
    const map = new Map<string, string>();
    for (const fmt of formatOptions) {
      map.set(fmt.id, fmt.name);
    }
    return map;
  }, [formatOptions]);

  async function invalidateTables() {
    void queryClient.invalidateQueries({ queryKey: ["tables-directory"] });
    void queryClient.invalidateQueries({ queryKey: ["my-active-session"] });
    if (eventId) {
      await queryClient.invalidateQueries({
        queryKey: ["event-detail", eventId],
      });
    }
  }

  const rawLobbyEvent = eventDetailQuery.data?.event as
    | Record<string, unknown>
    | undefined;
  // A refused detail read can also mean a private table. Wait for the
  // invitation preview to confirm that the table is actually gone.
  const goneInviteId = preview === null ? activeInvite?.eventId : undefined;
  const inviteMode = inviteTable?.playMode ?? rawLobbyEvent?.play_mode ?? rawLobbyEvent?.playMode;
  const returnToTables = inviteMode === "collection" ? "/collection/tables" : "/open-play/tables";
  useEffect(() => {
    if (!goneInviteId) return;
    removeUnavailableTable(queryClient, goneInviteId);
    toast.error(...unavailableTableToast);
    void navigate(returnToTables, { replace: true });
  }, [goneInviteId, queryClient, navigate, returnToTables]);
  const lobbyFormatId =
    typeof rawLobbyEvent?.format_id === "string" && rawLobbyEvent.format_id.length > 0
      ? rawLobbyEvent.format_id
      : null;
  const lobbyAllowCustomCards = rawLobbyEvent?.allow_custom_cards === true;
  const lobbyCardSource =
    typeof rawLobbyEvent?.card_source === "string"
      ? rawLobbyEvent.card_source
      : null;
  const lobbySelfDeckRevisionId = useMemo(() => {
    if (!owner?.accountId) return null;
    const rawSeat = (eventDetailQuery.data?.participants ?? []).find(
      (p) =>
        p.dropped !== true &&
        (("is_self" in p && p.is_self === true) ||
          ("account_id" in p ? p.account_id : p.accountId) === owner.accountId),
    );
    if (!rawSeat) return null;
    const rev =
      "deck_revision_id" in rawSeat
        ? rawSeat.deck_revision_id
        : rawSeat.deckRevisionId;
    return typeof rev === "string" && rev.length > 0 ? rev : null;
  }, [eventDetailQuery.data?.participants, owner?.accountId]);

  const ownDeckItems = useMemo(() => {
    const pages = deckLibraryQuery.data?.pages ?? [];
    const filterMode = inviteTable?.playMode ?? (eventId
      ? rawLobbyEvent?.play_mode === "open"
        ? "open"
        : "collection"
      : activeMode);
    return pages.flatMap((page) =>
      page.items.filter(
        (d) => d.mode === filterMode && Boolean(d.currentRevisionId),
      ),
    );
  }, [
    activeMode,
    deckLibraryQuery.data?.pages,
    eventId,
    inviteTable,
    rawLobbyEvent?.play_mode,
  ]);

  const lobbyDeckCandidates = useMemo<LobbyDeckCandidate[]>(() => {
    if (!needsDeckPages || lobbyCardSource !== "constructed") return [];
    return ownDeckItems
      .filter((d) => !lobbyFormatId || d.format.id === lobbyFormatId)
      .map((d): LobbyDeckCandidate => {
        const revId = d.currentRevisionId!;
        const cached = deckIssuesCache[d.id];
        const cachedHasIssues =
          cached?.revisionId === revId &&
          cached?.formatId === d.format.id &&
          cached.issues.length > 0;
        const customBlocked = !lobbyAllowCustomCards && Boolean(d.hasCustomCards);
        return {
          id: d.id,
          revisionId: revId,
          knownInvalid:
            cachedHasIssues ||
            customBlocked ||
            Boolean(rejectedDeckIssues[revId]),
        };
      });
  }, [
    deckIssuesCache,
    lobbyAllowCustomCards,
    lobbyCardSource,
    lobbyFormatId,
    needsDeckPages,
    ownDeckItems,
    rejectedDeckIssues,
  ]);

  const priorityRevisionIds = useMemo(() => {
    const hostDeckRevisionId = location.state?.hostDeckId
      ? ownDeckItems.find((d) => d.id === location.state?.hostDeckId)
          ?.currentRevisionId
      : null;
    return [lobbySelfDeckRevisionId, hostDeckRevisionId];
  }, [lobbySelfDeckRevisionId, location.state?.hostDeckId, ownDeckItems]);

  const deckReadiness = useLobbyDeckReadiness({
    enabled: Boolean(
      needsDeckPages &&
        lobbyCardSource === "constructed" &&
        !deckLibraryQuery.isPending &&
        (!hasNextPage || isFetchNextPageError),
    ),
    decks: lobbyDeckCandidates,
    allowCustomCards: lobbyAllowCustomCards,
    priorityRevisionIds,
  });

  const ownDecks: LobbyDeckOption[] = useMemo(() => {
    return ownDeckItems.map((d): LobbyDeckOption => {
      const revId = d.currentRevisionId ?? d.id;
      const artUrl =
        d.faceCard?.kind === "official"
          ? (toArtCropUrl(d.faceCard.artUrl) ?? d.faceCard.artUrl)
          : null;
      const cached = deckIssuesCache[d.id];
      const cachedIssues =
        cached?.revisionId === d.currentRevisionId &&
        cached?.formatId === d.format.id
          ? cached.issues
          : null;
      const { hasIssues, issueMessage } = resolveLobbyDeckIssue({
        hasCustomCards: d.hasCustomCards,
        allowCustomCards: lobbyAllowCustomCards,
        cachedIssues,
        inspectedIssue: deckReadiness.issuesByRevision[revId],
        rejectedIssue: rejectedDeckIssues[revId],
      });
      return {
        id: d.id,
        revisionId: revId,
        name: d.name,
        formatId: d.format.id,
        formatName: d.format.name,
        showcaseArtUrl: artUrl,
        appearance: {
          colors: (d.colorIdentity ?? []) as readonly ManaColor[],
          faceArt: artUrl,
        },
        hasIssues,
        issueMessage,
      };
    });
  }, [
    deckIssuesCache,
    deckReadiness.issuesByRevision,
    lobbyAllowCustomCards,
    ownDeckItems,
    rejectedDeckIssues,
  ]);

  async function handleCreateTable(payload: HostTablePayload) {
    if (!owner || !services) {
      toast.error("Sign in to create a table.");
      return;
    }
    setSubmittingHost(true);
    const lobbyModule = import("./TableLobbyView").catch(() => null);
    try {
      const token = await ownerBearer(services, owner);
      const res = await services.api.createEventLobby(token, {
        playMode: payload.playMode,
        title: payload.title,
        cardSource: payload.cardSource,
        tournamentStructure: payload.tournamentStructure,
        tableProfileRevisionId: payload.tableProfileRevisionId,
        ...(payload.formatId ? { formatId: payload.formatId } : {}),
        ...(payload.cardPoolId ? { cardPoolId: payload.cardPoolId } : {}),
        ...(payload.commanderBracket !== undefined
          ? { commanderBracket: payload.commanderBracket }
          : {}),
        ...(payload.cubeRevisionId
          ? { cubeRevisionId: payload.cubeRevisionId }
          : {}),
        ...(payload.limitedOwnership
          ? { limitedOwnership: payload.limitedOwnership }
          : {}),
        ...(payload.packFundingMode
          ? { packFundingMode: payload.packFundingMode }
          : {}),
        ...(payload.requiredSealedProductId
          ? { requiredSealedProductId: payload.requiredSealedProductId }
          : {}),
        ...(payload.requiredProductQty !== undefined
          ? { requiredProductQty: payload.requiredProductQty }
          : {}),
        ...(payload.hostOwnedPacksToUse !== undefined
          ? { hostOwnedPacksToUse: payload.hostOwnedPacksToUse }
          : {}),
        ...(payload.poolId ? { poolId: payload.poolId } : {}),
        ...(payload.entryProductUnitCoins !== undefined
          ? { entryProductUnitCoins: payload.entryProductUnitCoins }
          : {}),
        ...(payload.packMix ? { packMix: payload.packMix } : {}),
        ...(payload.packMixLabel ? { packMixLabel: payload.packMixLabel } : {}),
        ...(payload.prizeSlots && payload.prizeSlots.length > 0
          ? { prizeSlots: payload.prizeSlots }
          : {}),
        targetSeats: payload.targetSeats,
        totalRounds: payload.totalRounds,
        visibility: payload.visibility,
        allowAiBots: payload.allowAiBots,
        hostIsSpectator: payload.hostIsSpectator,
        planechaseEnabled: payload.planechaseEnabled,
        conspiracyEnabled: payload.conspiracyEnabled,
        ...(payload.rangeOfInfluence !== undefined
          ? { rangeOfInfluence: payload.rangeOfInfluence }
          : {}),
        hostExtraFeeCoins: payload.hostExtraFeeCoins,
      });
      if (res.status === "success") {
        const created = res.data.eventId;
        setHostDialogOpen(false);
        setHostDeckId(null);
        setHostInitialFormat(null);
        setHostInitialCubeId(null);
        // Keep the first seat data warm when fast, but never let a transient
        // prefetch hiccup keep the Create Table modal stuck open.
        await Promise.allSettled([
          lobbyModule,
          queryClient.prefetchQuery({
            queryKey: ["event-detail", created, owner.accountId],
            retry: false,
            queryFn: async ({ signal }) => {
              const detail = await services.api.readEventDetail(token, created, signal);
              if (detail.status !== "success") throw new Error("Couldn’t load this table.");
              return detail.data;
            },
          }),
        ]);
        void invalidateTables();
        await navigate(`/events/${created}`, { state: { hostDeckId } });
      } else {
        if (res.status === "error") {
          const active = await services.api.readMyActiveSession(token).catch(() => null);
          const recoveredId =
            active?.status === "success" ? active.data.activeSyncEvent?.eventId : null;
          if (recoveredId) {
            setHostDialogOpen(false);
            setHostDeckId(null);
            setHostInitialFormat(null);
            setHostInitialCubeId(null);
            void invalidateTables();
            await navigate(`/events/${recoveredId}`, { state: { hostDeckId } });
            return;
          }
        }
        toast.error(
          gameModeErrorMessage(
            extractFailMessage(res, "Could not create table."),
          ),
        );
      }
    } catch {
      toast.error("Couldn’t create the table. Try again.");
    } finally {
      setSubmittingHost(false);
    }
  }

  // Auto-navigate guests & hosts out of Table Lobby when the event transitions out of "lobby".
  const polledEventRaw = eventDetailQuery.data?.event as
    Record<string, unknown> | undefined;
  const polledEventState =
    typeof polledEventRaw?.state === "string" ? polledEventRaw.state : null;
  const polledCardSource =
    typeof polledEventRaw?.card_source === "string"
      ? polledEventRaw.card_source
      : null;
  const polledPlayMode =
    polledEventRaw?.play_mode === "open" ? "open" : "collection";
  const polledStructure =
    typeof polledEventRaw?.tournament_structure === "string"
      ? polledEventRaw.tournament_structure
      : null;
  const polledActiveMatchId =
    typeof polledEventRaw?.active_match_id === "string" &&
    polledEventRaw.active_match_id.length > 0
      ? polledEventRaw.active_match_id
      : null;
  // A reservation can accept play/draw before a playable context exists.
  const awaitingLaunch = canQueryLive && !invitation && polledEventState === "running" &&
    polledStructure === "single_match" && !polledActiveMatchId;
  const openingKey = ["table-opening", eventId, owner?.accountId] as const;
  const openingSession = useQuery({
    queryKey: openingKey,
    enabled: awaitingLaunch,
    retry: false,
    networkMode: "always",
    // The transaction can commit while the original POST is still in flight.
    // Keep the chooser and active match observable throughout that request.
    queryFn: async ({ signal }) => {
      if (!services || !owner) return null;
      const result = await services.api.readMyActiveSession(
        await ownerBearer(services, owner),
        AbortSignal.any([signal, AbortSignal.timeout(4_000)]),
      );
      if (result.status !== "success") throw new Error("Couldn’t verify the starting player.");
      const previous = queryClient.getQueryData<{ display?: ActiveMatchSummary }>(openingKey);
      return {
        ...result.data,
        display: displayedOpening(result.data.activeMatch, previous?.display),
      };
    },
    refetchInterval: ({ state }) => state.status === "error" ? 5_000 : 750,
  });
  const sessionMatch = openingSession.data?.activeMatch;
  const sessionMatchId = awaitingLaunch && sessionMatch?.eventId === eventId &&
    sessionMatch?.state === "active" ? sessionMatch.matchId : null;
  // awaitingStarter is private to the host. Every seated player needs the
  // authenticated reservation, including a non-host who won the roll.
  const choosingMatchId = awaitingLaunch && sessionMatch?.eventId === eventId &&
    sessionMatch?.state === "ready" && sessionMatch.opening && !sessionMatch.opening.firstSeatId
      ? sessionMatch.matchId : null;
  const polledHostIsSpectator =
    polledEventRaw?.host_is_spectator === true &&
    Boolean(
      owner?.accountId && polledEventRaw?.host_account_id === owner.accountId,
    );
  const polledViewerIsSeated = Boolean(
    owner?.accountId &&
      eventDetailQuery.data?.participants.some(
        (p) =>
          p.dropped !== true &&
          (("is_self" in p && p.is_self === true) ||
            ("account_id" in p ? p.account_id : p.accountId) === owner.accountId),
      ),
  );
  const polledViewerIsSpectator =
    polledHostIsSpectator ||
    (Boolean(owner?.accountId) &&
      Boolean(eventDetailQuery.data) &&
      !polledViewerIsSeated);
  const seatCount = eventDetailQuery.data?.participants.length ?? 0;
  // A public scheduled event stays readable after its unready entrants are removed.
  const removedAtDeadline = polledEventRaw?.origin === "system_scheduled" &&
    Boolean(owner?.accountId) && !polledViewerIsSeated;
  const warming = polledStructure === "single_match" && polledCardSource === "constructed" &&
    (polledEventState === "lobby" || polledEventState === "running") && Boolean(polledEventRaw?.countdown_ends_at);
  useEffect(() => {
    if (!warming) return;
    preloadRouteChunk(polledViewerIsSpectator ? "/spectate" : "/match");
    void import("../../match/warm-table").then(({ warmTable }) =>
      warmTable(queryClient, seatCount)).catch(() => {});
  }, [warming, polledViewerIsSpectator, queryClient, seatCount]);

  function enterTable(
    id: string,
    gameId?: string | null,
    contextId?: string | null,
  ) {
    // The POST and the session observer can see the same commit in one tick.
    if (enteringMatch.current === id) return;
    enteringMatch.current = id;
    void import("../../match/warm-table").then(({ warmTable }) =>
      warmTable(queryClient, seatCount, id)).catch(() => {});
    if (!polledViewerIsSpectator && owner && eventDetailQuery.data) {
      const players = eventDetailQuery.data.participants.map(parseParticipant);
      const self = players.find((p) => p.accountId === owner.accountId);
      if (self) {
        setIntro({
          mode: "hosted",
          matchId: id,
          accountId: owner.accountId,
          deck: lobbyDeck(ownDecks.find(deck => deck.revisionId === self.deckRevisionId)),
        });
        // The start request can predate the first poll containing the dice.
        const latest = queryClient.getQueryData<typeof openingSession.data>(openingKey);
        const roll = launchRoll(latest?.display, eventId, id, gameId);
        carryLineup({
          ...publicLineup(String(polledEventRaw?.title ?? ""), owner.accountId, players),
          matchId: id,
          arriving: true,
          roll: roll && lobbyOpening(roll, players),
        });
      }
    }
    return navigate(
      matchPath(
        id,
        polledViewerIsSpectator,
        gameId,
        contextId,
        polledStructure === "single_match" ? null : (eventId ?? null),
        polledPlayMode,
      ),
      { replace: true },
    );
  }
  useEffect(() => {
    if (!eventId || invitation || !polledEventState || polledEventState === "lobby") {
      return;
    }
    if (removedAtDeadline || polledEventState === "canceled" || polledEventState === "cancelled") {
      navigate(
        polledPlayMode === "open" ? "/open-play/tables" : "/collection/tables",
        { replace: true },
      );
      return;
    }
    if (polledEventState === "running" && polledStructure === "single_match") {
      const activeId = polledActiveMatchId ?? sessionMatchId ?? (polledViewerIsSpectator ? null : choosingMatchId);
      if (activeId && busyActionRef.current !== "leave") {
        void enterTable(activeId);
      }
      // Single matches go straight to their table, including reserved games.
      return;
    }
    if (polledEventState === "drafting") {
      // Keep the assigned lineup visible while the draft bundle loads.
      let cancelled = false;
      const enter = () => {
        if (!cancelled) navigate(`/events/${eventId}/draft`, { replace: true });
      };
      void routeLoaders.eventsDraft().then(enter, enter);
      return () => {
        cancelled = true;
      };
    } else if (polledEventState === "deckbuilding") {
      navigate(`/events/${eventId}/deckbuild`, { replace: true });
    } else if (
      polledEventState === "running" ||
      polledEventState === "completed"
    ) {
      navigate(`/events/${eventId}/hub`, { replace: true });
    }
    return undefined;
  }, [
    eventId,
    navigate,
    polledActiveMatchId,
    sessionMatchId,
    choosingMatchId,
    polledViewerIsSpectator,
    polledEventState,
    polledHostIsSpectator,
    polledPlayMode,
    removedAtDeadline,
    polledStructure,
    location.hash,
  ]);

  const detail = eventDetailQuery.data;
  const lobbyViewModel = useMemo(() => {
    if (!eventId) return null;
    const rawEvent = detail?.event as Record<string, unknown> | undefined;
    const resolvedProfileKey =
      rawEvent?.table_profile_key ??
      resolvedProfiles.find((p) => p.id === rawEvent?.table_profile_revision_id)
        ?.key ??
      null;
    const participants: TableParticipantPreview[] = (
      detail?.participants ?? []
    ).map(parseParticipant);
    const isHostUser = Boolean(
      owner?.accountId && rawEvent?.host_account_id === owner.accountId,
    );
    const isSeatedMember = Boolean(
      owner?.accountId &&
      participants.some((p) => p.accountId === owner.accountId),
    );
    const parsedTable: TableSummary | null = rawEvent
      ? parseTableSummary({
          ...rawEvent,
          ...(resolvedProfileKey
            ? { table_profile_key: resolvedProfileKey }
            : {}),
          is_host: isHostUser,
          is_member: isHostUser || isSeatedMember,
        })
      : null;
    const lentDecks: TableLentDeck[] = (detail?.lentDecks ?? []).map(
      parseLentDeck,
    );
    const prizeSlots: TablePrizeSlot[] = (detail?.prizeSlots ?? []).map(
      parsePrizeSlot,
    );
    const messages: TableChatMessage[] = (detail?.messages ?? []).map(
      parseChatMessage,
    );
    return { parsedTable, participants, lentDecks, prizeSlots, messages };
  }, [detail, eventId, owner?.accountId, resolvedProfiles]);

  const showAllowance = Boolean(
    canQueryLive &&
    lobbyViewModel?.parsedTable?.isHost &&
    lobbyViewModel.parsedTable.allowAiBots &&
    lobbyViewModel.parsedTable.origin === "player" &&
    lobbyViewModel.parsedTable.state === "lobby",
  );
  const quotaQuery = useQuery({
    queryKey: ["ai-quota", owner?.accountId, eventId],
    enabled: showAllowance,
    staleTime: 0,
    refetchOnMount: "always",
    refetchInterval: 30_000,
    retry: 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Account unavailable.");
      const result = await services.api.aiQuota(
        await ownerBearer(services, owner),
        signal,
      );
      if (result.status !== "success") {
        throw new Error(extractFailMessage(result, "Couldn’t check limit."));
      }
      return result.data;
    },
  });
  const quota =
    showAllowance &&
    !quotaQuery.isError &&
    quotaQuery.data?.accountId === owner?.accountId
      ? quotaQuery.data
      : null;
  const refreshQuota = quotaQuery.refetch;
  useEffect(() => {
    if (!quota) return;
    const remaining = Date.parse(quota.resetsAt) - Date.now();
    if (!Number.isFinite(remaining)) return;
    const timer = window.setTimeout(
      () => void refreshQuota(),
      Math.max(1000, remaining + 100),
    );
    return () => window.clearTimeout(timer);
  }, [quota?.resetsAt, refreshQuota]);

  function joinDialog(table: TableSummary, onClose: () => void) {
    return (
      <Suspense fallback={null}>
        <LazyJoinTableDialog
          key={table.id}
          table={table}
          formatName={table.formatId ? (formatNameById.get(table.formatId) ?? null) : null}
          packs={resolvedPacks}
          coinBalance={Number.isSafeInteger(Number(accountSummary?.wallet.available))
            ? Number(accountSummary?.wallet.available) : null}
          joining={joiningId === table.id}
          onClose={onClose}
          onConfirm={(target, payload) => void handleConfirmJoin(target, payload)}
        />
      </Suspense>
    );
  }

  if (eventId && activeInvite) {
    if (preview?.state === "seated") return <Navigate to={`/events/${eventId}`} replace />;
    if (previewQuery.isPending) {
      return (
        <StageEmpty>
          <LoadingState
            label={invitation ? "Opening invitation…" : "Loading table…"}
          >
            {null}
          </LoadingState>
        </StageEmpty>
      );
    }
    const leave = () => void navigate(returnToTables, { replace: true });
    if (!inviteTable) {
      if (previewQuery.isError) {
        return (
          <StageEmpty>
            <EmptyState
              illustration="tables"
              title="Couldn’t load this table"
              action={
                <div style={{ display: "flex", gap: "10px" }}>
                  <ActionButton treatment="compact-form" onClick={leave}>
                    Back to tables
                  </ActionButton>
                  <ActionButton
                    treatment="compact-form"
                    emphasis="primary"
                    pending={previewQuery.isFetching}
                    onClick={() => void previewQuery.refetch()}
                  >
                    Retry
                  </ActionButton>
                </div>
              }
            />
          </StageEmpty>
        );
      }
      const blocked = invitationBlockedCopy(
        preview?.state === "full" ||
          preview?.state === "friends_only" ||
          preview?.state === "private"
          ? preview.state
          : null,
      );
      return (
        <StageEmpty>
          <EmptyState
            illustration={blocked.illustration}
            title={blocked.title}
            action={
              <ActionButton treatment="compact-form" onClick={leave}>
                Back to tables
              </ActionButton>
            }
          />
        </StageEmpty>
      );
    }
    return joinDialog(inviteTable, leave);
  }

  // Live Table Lobby view (`/events/:eventId`)
  if (eventId) {
    const parsedTable = lobbyViewModel?.parsedTable ?? null;
    const participants = lobbyViewModel?.participants ?? [];
    const lentDecks = lobbyViewModel?.lentDecks ?? [];
    const prizeSlots = lobbyViewModel?.prizeSlots ?? [];
    const messages = lobbyViewModel?.messages ?? [];

    if (!parsedTable && eventDetailQuery.isError) {
      const leave = () => void navigate("/open-play/tables", { replace: true });
      return (
        <StageEmpty>
          <EmptyState
            illustration="tables"
            title="Couldn’t load this table"
            action={
              <div style={{ display: "flex", gap: "10px" }}>
                <ActionButton treatment="compact-form" onClick={leave}>
                  Back to tables
                </ActionButton>
                <ActionButton
                  treatment="compact-form"
                  emphasis="primary"
                  onClick={() => void eventDetailQuery.refetch()}
                  pending={eventDetailQuery.isFetching}
                >
                  Retry
                </ActionButton>
              </div>
            }
          />
        </StageEmpty>
      );
    }
    if (!parsedTable) {
      return (
        <StageEmpty>
          <LoadingState label="Loading table…">{null}</LoadingState>
        </StageEmpty>
      );
    }

    const liveReturnPath =
      parsedTable.playMode === "open"
        ? "/open-play/tables"
        : "/collection/tables";

    function showIssue(message: string) {
      setAdmissionIssue(message);
    }
    // Ready, Unready and Stop all write only this seat. Serialize rapid
    // reversals so a late Ready response can never overwrite a later Stop.
    async function toggleReady(next: boolean, failedDeadline?: string) {
      if (!owner || !services || !parsedTable || launchRef.current) return;
      if (readiness.current) {
        readiness.current.next = next;
        setReadyIntent(next);
        return;
      }
      if (blocksReadiness(busyActionRef.current ?? busyAction)) return;
      // A failed start releases our vote in the background. Keep the reason
      // visible until the player changes the lineup or tries again.
      if (!failedDeadline) setAdmissionIssue(null);
      const attemptedRevisionId =
        participants.find(
          (p) => p.isSelf || p.accountId === owner.accountId,
        )?.deckRevisionId ?? null;
      const change = { next, controller: new AbortController() };
      readiness.current = change;
      setReadyIntent(next);
      const { signal } = change.controller;
      try {
        const token = await ownerBearer(services, owner);
        let releaseDeadline = failedDeadline;
        while (!signal.aborted) {
          const requested = change.next;
          const res = await services.api.setEventReady(
            token,
            parsedTable.id,
            requested,
            signal,
            requested ? undefined : releaseDeadline,
          );
          releaseDeadline = undefined;
          if (signal.aborted) return;
          if (res.status !== "success") {
            if (!failedDeadline) {
              const message = extractFailMessage(res, "Could not update ready state.");
              showIssue(message);
              const deckRejection = requested
                ? extractDeckRejectionMessage(res)
                : null;
              if (deckRejection && attemptedRevisionId) {
                setRejectedDeckIssues((prev) =>
                  prev[attemptedRevisionId] === deckRejection
                    ? prev
                    : { ...prev, [attemptedRevisionId]: deckRejection },
                );
              }
            }
            return;
          }
          // Discard any poll that began before the server acknowledged the
          // change. Don't block the next click on a full roster/chat fetch.
          await queryClient.cancelQueries({ queryKey: detailKey });
          if (signal.aborted) return;
          const ack = res.data;
          queryClient.setQueryData<typeof detail>(detailKey, (current) => {
            if (!current || current.event.state !== "lobby") return current;
            return {
              ...current,
              event: { ...current.event, countdown_ends_at: ack.countdownEndsAt },
              participants: current.participants.map((seat) =>
                parseParticipant(seat).accountId === owner.accountId
                  ? { ...seat, is_ready: ack.isReady }
                  : seat,
              ),
            };
          });
          if (change.next === requested) return;
        }
      } catch {
        if (!signal.aborted && !failedDeadline) showIssue("Could not update ready state.");
      } finally {
        if (readiness.current === change) {
          readiness.current = null;
          setReadyIntent(null);
          void invalidateTables();
        }
      }
    }
    async function runLobbyAction(
      actionKey: string,
      fn: (token: string) => Promise<{ status: string; data?: unknown }>,
      fallbackError: string,
      successToast?: string,
      onSuccessData?: (data: unknown) => Promise<void> | void,
    ) {
      if (!owner || !services) {
        toast.error(fallbackError);
        return false;
      }
      if (busyActionRef.current || busyAction || readiness.current) return false;
      busyActionRef.current = actionKey;
      setBusyAction(actionKey);
      try {
        const token = await ownerBearer(services, owner);
        const res = await fn(token);
        if (res.status === "success") {
          if (actionKey === "deck" || actionKey.startsWith("bot")) setAdmissionIssue(null);
          if (onSuccessData) await onSuccessData(res.data);
          if (successToast) toast.success(successToast);
          await invalidateTables();
          return true;
        } else {
          const message = extractFailMessage(res, fallbackError);
          if (actionKey === "deck") showIssue(message);
          else toast.error(message);
          if (actionKey.startsWith("bot")) void refreshQuota();
          // A rejected readiness check can revoke a stale bot or deck check.
          await invalidateTables();
        }
      } catch {
        toast.error(fallbackError);
        invalidateTables();
      } finally {
        if (busyActionRef.current === actionKey) {
          busyActionRef.current = null;
        }
        setBusyAction((current) => current === actionKey ? null : current);
      }
      return false;
    }

    return (
      <Suspense
        fallback={
          <StageEmpty>
            <LoadingState label="Loading table…">{null}</LoadingState>
          </StageEmpty>
        }
      >
        <LazyTableLobbyView
          key={parsedTable.id}
          table={parsedTable}
          selfAccountId={owner?.accountId ?? null}
          participants={participants}
          lentDecks={lentDecks}
          prizeSlots={prizeSlots}
          messages={messages}
          formatName={
            parsedTable.formatId
              ? (formatNameById.get(parsedTable.formatId) ?? null)
              : null
          }
          ownDecks={ownDecks}
          busyAction={sessionMatchId ? "start" : busyAction ?? (readyIntent !== null ? "ready" : null)}
          launchFailed={failedLaunch?.id === parsedTable.id &&
            failedLaunch.deadline === (parsedTable.countdownEndsAt ?? null) &&
            !sessionMatchId && !polledActiveMatchId}
          admissionIssue={admissionIssue}
          rejectedDeckIssues={rejectedDeckIssues}
          preferredDeckId={parsedTable.isHost ? location.state?.hostDeckId : null}
          findingDeck={deckLibraryQuery.isPending || (hasNextPage && !isFetchNextPageError)}
          checkingDecks={deckReadiness.pending}
          sendingMessage={sendingMessage}
          quota={quota ?? null}
          checkingQuota={(quotaQuery.isPending || quotaQuery.isFetching) && !quota}
          onRetryQuota={() => void refreshQuota()}
          onUpdateVisibility={(nextVisibility: EventVisibility) =>
            void runLobbyAction(
              "visibility",
              (token) =>
                services!.api.updateEventVisibility(
                  token,
                  parsedTable.id,
                  nextVisibility,
                ),
              "Could not update visibility.",
            )
          }
          onSelectDeck={(deckRevisionId) =>
            void runLobbyAction(
              "deck",
              (token) =>
                services!.api.selectEventDeck(
                  token,
                  parsedTable.id,
                  deckRevisionId,
                ),
              "Could not select deck.",
              undefined,
              async (data) => {
                const ackRevisionId =
                  data &&
                  typeof data === "object" &&
                  "deckRevisionId" in data &&
                  (typeof (data as Record<string, unknown>).deckRevisionId === "string" ||
                    (data as Record<string, unknown>).deckRevisionId === null)
                    ? ((data as Record<string, unknown>).deckRevisionId as string | null)
                    : deckRevisionId;
                // Discard any poll started before the deck change committed so
                // a stale response cannot revert the selected revision.
                await queryClient.cancelQueries({ queryKey: detailKey });
                queryClient.setQueryData<typeof detail>(detailKey, (current) => {
                  if (!current) return current;
                  return {
                    ...current,
                    participants: current.participants.map((seat) => {
                      const parsed = parseParticipant(seat);
                      if (!parsed.isSelf && parsed.accountId !== owner?.accountId) {
                        return seat;
                      }
                      const changed = parsed.deckRevisionId !== ackRevisionId;
                      return {
                        ...seat,
                        deck_revision_id: ackRevisionId,
                        deck_submitted: Boolean(ackRevisionId),
                        ...(changed ? { is_ready: false } : {}),
                      };
                    }),
                  };
                });
              },
            )
          }
          readyIntent={readyIntent}
          onToggleReady={(ready) => {
            // A fresh vote supersedes the prior failure, including when the
            // server released our last vote after rejecting the start.
            setFailedLaunch(null);
            toggleReady(ready);
          }}
          onStart={async () => {
            if (!owner || !services) {
              toast.error("Could not start table.");
              return;
            }
            if (launchRef.current || readiness.current) return;
            const launch = new AbortController();
            launchRef.current = launch;
            setAdmissionIssue(null);
            setFailedLaunch(null);
            busyActionRef.current = "start";
            setBusyAction("start");
            let opened = false;
            let failed = false;
            const failedToOpen = () => {
              failed = true;
              setFailedLaunch({ id: parsedTable.id, deadline: parsedTable.countdownEndsAt ?? null });
            };
            try {
              const token = await launchRead(ownerBearer(services, owner), launch.signal);
              const single = parsedTable.tournamentStructure === "single_match";
              const start = () =>
                services.api.startEventLobby(
                  token,
                  parsedTable.id,
                  // Only live constructed games can reconcile a missing response
                  // through the game's authenticated opening session.
                  single && parsedTable.cardSource === "constructed"
                    ? AbortSignal.any([launch.signal, AbortSignal.timeout(12_000)])
                    : launch.signal,
                );
              // A returning host reads the current reservation before resuming.
              // The chooser and an already live match are handled by the observer.
              const initial = parsedTable.state === "running" && single
                ? { status: "success" as const, data: { preparing: true, state: "running" } }
                : await startAfterCountdown(
                    parsedTable.countdownEndsAt,
                    start,
                    async () => {
                      const fresh = await launchRead(eventDetailQuery.refetch(), launch.signal);
                      if (fresh.isError) throw fresh.error;
                      const event = fresh.data?.event;
                      return event?.state === "lobby" ? parseTableSummary(event).countdownEndsAt : null;
                    },
                    launch.signal,
                  );
              if (!initial) return;
              if (single && (initial.status === "error" ||
                  (initial.status === "success" && initial.data.preparing === true))) {
                void eventDetailQuery.refetch({ cancelRefetch: false });
              }
              const res = single ? await followLaunch(initial, {
                eventId: parsedTable.id,
                signal: launch.signal,
                start,
                session: async () => {
                  const current = await openingSession.refetch({ cancelRefetch: false });
                  return current.isError ? null : current.data ?? null;
                },
              }) : initial;
              if (!res || launch.signal.aborted) return;
              if (res.status === "success") {
                invalidateTables();
                const nextState = String(res.data.state ?? "");
                const startedMatchId =
                  typeof res.data.matchId === "string" &&
                  res.data.matchId.trim()
                    ? res.data.matchId.trim()
                    : null;
                const startedGameId =
                  typeof res.data.gameId === "string" &&
                  res.data.gameId.trim()
                    ? res.data.gameId.trim()
                    : null;
                const startedContextId =
                  typeof res.data.contextId === "string" &&
                  res.data.contextId.trim()
                    ? res.data.contextId.trim()
                    : null;
                if (nextState === "drafting") await eventDetailQuery.refetch();
                else if (nextState === "deckbuilding")
                  navigate(`/events/${parsedTable.id}/deckbuild`);
                else if (parsedTable.tournamentStructure === "single_match") {
                  if (startedMatchId) {
                    await enterTable(startedMatchId, startedGameId, startedContextId);
                    opened = true;
                  } else {
                    failedToOpen();
                    showIssue("The match hasn’t opened yet.");
                  }
                } else {
                  navigate(`/events/${parsedTable.id}/hub`);
                }
              } else {
                failedToOpen();
                showIssue(res.status === "error"
                  ? "Couldn’t confirm the table started. Check your connection."
                  : extractFailMessage(res, "Could not start table."));
                invalidateTables();
                if (showAllowance) void refreshQuota();
              }
            } catch {
              if (!launch.signal.aborted) {
                failedToOpen();
                showIssue("Couldn’t reach the table.");
              }
            } finally {
              if (launchRef.current === launch) {
                let releaseVote = false;
                // Release only our ready vote on the exact failed countdown.
                // A committed reservation belongs to the session observer.
                if (failed && parsedTable.countdownEndsAt && !enteringMatch.current) {
                  const fresh = await launchRead(eventDetailQuery.refetch(), launch.signal).catch(() => null);
                  const event = fresh?.data?.event;
                  releaseVote = !launch.signal.aborted && !fresh?.isError &&
                    !enteringMatch.current && !readiness.current &&
                    releaseFailedVote(parsedTable.countdownEndsAt, event ? parseTableSummary(event) : null);
                }
                if (launchRef.current === launch) {
                  launchRef.current = null;
                  if (!opened) {
                    if (busyActionRef.current === "start") busyActionRef.current = null;
                    setBusyAction(null);
                  }
                  if (releaseVote && parsedTable.countdownEndsAt) void toggleReady(false, parsedTable.countdownEndsAt);
                }
              }
            }
          }}
          onAddBot={(seatIndex, aiTier, teamRef) =>
            void runLobbyAction(
              "bot",
              (token) =>
                services!.api.addEventAiBotSeat(token, parsedTable.id, {
                  seatIndex,
                  aiTier,
                  teamRef,
                }),
              "Could not add bot.",
            )
          }
          onSetBotTier={(participant, nextTier) =>
            void runLobbyAction(
              `bot-tier:${participant.id}`,
              (token) =>
                services!.api.setEventAiBotTier(
                  token,
                  parsedTable.id,
                  participant.id,
                  nextTier,
                ),
              "Could not update bot tier.",
            )
          }
          onKickParticipant={(participantId) =>
            void runLobbyAction(
              `kick:${participantId}`,
              (token) =>
                services!.api.kickEventParticipant(
                  token,
                  parsedTable.id,
                  participantId,
                ),
              "Could not remove participant.",
              "Removed from table.",
            )
          }
          onDesignateEmperor={(participantId) =>
            void runLobbyAction(
              `emperor:${participantId}`,
              (token) => services!.api.designateEventEmperor(token, parsedTable.id, participantId),
              "Could not assign Emperor.",
            )
          }
          onSwitchTeam={(participantId, nextTeam) =>
            void runLobbyAction(
              `team:${participantId}`,
              (token) =>
                services!.api.switchEventTeam(
                  token,
                  parsedTable.id,
                  nextTeam,
                  participantId,
                ),
              "Could not switch team.",
            )
          }
          onSetLentDecks={(participantId, deckIds) =>
            runLobbyAction(
              "lend",
              (token) =>
                services!.api.setEventLentDecks(
                  token,
                  parsedTable.id,
                  participantId,
                  deckIds,
                ),
              "Could not update lent decks.",
            )
          }
          onSendMessage={async (body) => {
            if (!owner || !services) {
              toast.error("Could not send message.");
              return false;
            }
            setSendingMessage(true);
            try {
              const token = await ownerBearer(services, owner);
              const res = await services.api.sendEventChatMessage(
                token,
                parsedTable.id,
                body,
              );
              if (res.status === "success") {
                invalidateTables();
              } else {
                toast.error(extractFailMessage(res, "Could not send message."));
              }
              return res.status === "success";
            } catch {
              toast.error("Could not send message. Try again.");
              return false;
            } finally {
              setSendingMessage(false);
            }
          }}
          onLeave={async () => {
            if (!polledViewerIsSeated) {
              navigate(liveReturnPath);
              return;
            }
            if (!owner || !services) {
              toast.error("Could not leave table.");
              return;
            }
            if (busyActionRef.current === "leave") return;
            // A pending host retry must not navigate back into a dropped match.
            launchRef.current?.abort();
            launchRef.current = null;
            busyActionRef.current = "leave";
            setBusyAction("leave");
            try {
              const token = await ownerBearer(services, owner);
              const res = parsedTable.state === "running"
                ? await services.api.dropFromEvent(token, parsedTable.id)
                : await services.api.leaveEventLobby(token, parsedTable.id);
              if (res.status === "success") {
                invalidateTables();
                navigate(liveReturnPath);
              } else {
                const msg = extractFailMessage(res, "Could not leave table.");
                if (msg.toLowerCase().includes("not seated")) {
                  invalidateTables();
                  navigate(liveReturnPath);
                } else {
                  toast.error(msg);
                }
              }
            } catch {
              toast.error("Could not leave table. Try again.");
            } finally {
              if (busyActionRef.current === "leave") busyActionRef.current = null;
              setBusyAction(null);
            }
          }}
          onCancel={async () => {
            if (!owner || !services) {
              toast.error("Could not cancel table.");
              return;
            }
            busyActionRef.current = "cancel";
            setBusyAction("cancel");
            try {
              const token = await ownerBearer(services, owner);
              const res = await services.api.cancelEventLobby(
                token,
                parsedTable.id,
              );
              if (res.status === "success") {
                invalidateTables();
                navigate(liveReturnPath);
              } else {
                toast.error(extractFailMessage(res, "Could not cancel table."));
              }
            } finally {
              if (busyActionRef.current === "cancel") busyActionRef.current = null;
              setBusyAction(null);
            }
          }}
        />
      </Suspense>
    );
  }

  // Tables Browser view (`/open-play/tables` or `/collection/tables`)
  const missingFormats = formatOptions.length === 0;
  const missingProfiles = resolvedProfiles.length === 0;
  const loadingOptions = (missingFormats && formatsQuery.isFetching) ||
    (missingProfiles && profilesQuery.isFetching);
  const activeLobbyId =
    activeSessionQuery.data?.activeSyncEvent?.eventId ??
    tables.find((t) => t.isMember)?.id ??
    null;

  async function handleConfirmJoin(
    table: TableSummary,
    payload: JoinTableConfirmPayload,
  ) {
    if (!owner || !services) {
      toast.error("Sign in to join a table.");
      return;
    }
    setJoiningId(table.id);
    try {
      const token = await ownerBearer(services, owner);
      const res = await services.api.joinEventLobby(token, table.id, {
        ...(preview?.state === "available" && preview.event.id === table.id && preview.inviteCode
          ? { inviteCode: preview.inviteCode } : {}),
        ...(payload.ownedPacksToUse > 0
          ? { ownedPacksToUse: payload.ownedPacksToUse }
          : {}),
        ...(payload.ownedPackMix &&
        Object.keys(payload.ownedPackMix).length > 0
          ? { ownedPackMix: payload.ownedPackMix }
          : {}),
        ...(payload.poolId ? { poolId: payload.poolId } : {}),
      });
      if (res.status === "success") {
        setJoinTargetId(null);
        invalidateTables();
        navigate(`/events/${table.id}`, { replace: Boolean(invitation) });
      } else if (isTableUnavailable(res)) {
        removeUnavailableTable(queryClient, table.id);
        toast.error(...unavailableTableToast);
        if (activeInvite) {
          void navigate(returnToTables, { replace: true });
        } else {
          void setSelectedId((current) => current === table.id ? null : current);
          setJoinTargetId((current) => current === table.id ? null : current);
        }
      } else {
        toast.error(extractFailMessage(res, "Could not join table."));
        invalidateTables();
        if (res.status === "fail" && "seats" in res.data) {
          setJoinTargetId(null);
        }
        if (activeInvite) void previewQuery.refetch();
      }
    } catch {
      toast.error("Couldn’t join the table. Try again.");
    } finally {
      setJoiningId(null);
    }
  }

  async function handleLeaveFromBrowser(table: TableSummary) {
    if (!owner || !services) {
      toast.error("Could not update table.");
      return;
    }
    setLeavingId(table.id);
    try {
      const token = await ownerBearer(services, owner);
      const res = table.isHost
        ? await services.api.cancelEventLobby(token, table.id)
        : await services.api.leaveEventLobby(token, table.id);
      if (res.status === "success") {
        void setSelectedId((current) => current === table.id ? null : current);
        invalidateTables();
      } else {
        toast.error(extractFailMessage(res, "Could not update table."));
      }
    } finally {
      setLeavingId(null);
    }
  }

  return (
    <>
      <TablesBrowserPage
        mode={activeMode}
        tables={tables}
        selectedId={selectedId}
        onSelectTable={setSelectedId}
        formatNameById={formatNameById}
        activeLobbyId={activeLobbyId}
        loading={tablesListQuery.isFetching && !tablesListQuery.data}
        loadError={tablesListQuery.isError && tables.length === 0}
        joiningId={joiningId}
        leavingId={leavingId}
        onRetryLoad={() => void tablesListQuery.refetch({ cancelRefetch: false })}
        onOpenHostDialog={() => {
          setHostPoolId(null);
          setHostDeckId(null);
          setHostInitialFormat(null);
          setHostInitialCubeId(null);
          setHostDialogOpen(true);
        }}
        onJoinTable={(table) => {
          if (table.playMode === "open") {
            void handleConfirmJoin(table, {
              ownedPacksToUse: 0,
              poolId: null,
            });
            return;
          }
          setJoinTargetId(table.id);
        }}
        onReturnToLobby={(table) => navigate(`/events/${table.id}`)}
        onLeaveLobby={(table) => setLeaveConfirmTarget(table)}
      />

      <ConfirmationDialog
        open={leaveConfirmTarget !== null}
        title={
          leaveConfirmTarget?.isHost
            ? "Cancel this table?"
            : "Leave this table?"
        }
        description={
          leaveConfirmTarget?.isHost
            ? "All seated players return to Tables and any held entry fees or packs are released."
            : "Your seat opens up and any held entry fee or packs are released."
        }
        cancelLabel="Stay"
        confirmLabel={
          leaveConfirmTarget?.isHost ? "Cancel table" : "Leave table"
        }
        tone="danger"
        onCancel={() => setLeaveConfirmTarget(null)}
        onConfirm={() => {
          const target = leaveConfirmTarget;
          setLeaveConfirmTarget(null);
          if (target) void handleLeaveFromBrowser(target);
        }}
      />

      {joinTarget && joinDialog(joinTarget, () => setJoinTargetId(null))}

      {hostDialogOpen && (missingFormats || missingProfiles) && (
        <ConfirmationDialog
          open
          title="Create table"
          description={
            loadingOptions
              ? "Loading formats and game modes…"
              : "Couldn’t load the available formats and game modes."
          }
          cancelLabel="Cancel"
          confirmLabel="Retry"
          pending={loadingOptions}
          onCancel={() => setHostDialogOpen(false)}
          onConfirm={() => {
            if (missingFormats) void formatsQuery.refetch();
            if (missingProfiles) void profilesQuery.refetch();
          }}
        />
      )}
      {hostDialogOpen && !missingFormats && !missingProfiles && (
        <Suspense fallback={null}>
          <LazyHostTableDialog
            open={hostDialogOpen}
            mode={activeMode}
            profiles={resolvedProfiles}
            formats={formatOptions}
            initialFormat={hostInitialFormat}
            initialPoolId={activeMode === "open" ? hostPoolId : null}
            initialCubeId={hostInitialCubeId}
            packs={resolvedPacks}
            supplyLoading={
              !supplyPacksQuery.data && supplyPacksQuery.isFetching
            }
            retrySupply={
              !supplyPacksQuery.data && supplyPacksQuery.isError
                ? () => void supplyPacksQuery.refetch()
                : undefined
            }
            cubes={resolvedCubes}
            hostPrizeAssets={resolvedHostPrizeAssets}
            tradeRestricted={tradeRestricted}
            submitting={submittingHost}
            onClose={() => {
              setHostDialogOpen(false);
              setHostDeckId(null);
              setHostInitialFormat(null);
            }}
            onCreate={(payload) => void handleCreateTable(payload)}
          />
        </Suspense>
      )}
    </>
  );
}
