import { useEffect, useMemo, useState, type ReactElement } from "react";
import { useAtomValue } from "jotai";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { ManaColor } from "@spellwake/deck-box";
import type { EventPlayMode, EventVisibility } from "@spellwake/application-contracts";
import { LoadingState, toast } from "@spellwake/ui";
import { StageEmpty } from "../../components/StageEmpty";
import { deckIssuesCacheAtom } from "../../atoms/deck-shelf";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useAccountSummary, useDeckLibrary } from "../../data/account";
import { filterFormatsByScope } from "../../data/formats";
import { scryfallImage, toArtCropUrl } from "../../data/scryfall-images";
import { formatPrintingTreatmentTags } from "../../cosmetics/card-foils";
import {
  HostTableDialog,
  type FormatOption,
  type HostPrizeAssetOption,
  type HostTablePayload,
  type LimitedCubeOption,
  type LimitedPackOption,
  type TableProfileOption,
} from "./HostTableDialog";
import {
  JoinTableDialog,
  type JoinTableConfirmPayload,
} from "./JoinTableDialog";
import { TableLobbyView, type LobbyDeckOption } from "./TableLobbyView";
import { TablesBrowserPage } from "./TablesBrowserPage";
import {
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

function extractFailMessage(res: { status: string; data?: unknown }, fallback: string): string {
  if (res.status === "fail" && res.data && typeof res.data === "object") {
    const first = Object.values(res.data as Record<string, unknown>).find(
      (v): v is string => typeof v === "string" && v.trim().length > 0,
    );
    if (first) return first;
  }
  return fallback;
}

function buildDemoTables(mode: EventPlayMode): {
  tables: TableSummary[];
  formats: Map<string, string>;
  activeLobbyId: string | null;
} {
  const now = Date.now();
  const min = 60_000;
  const formats = new Map<string, string>([
    ["fmt-standard", "Standard"],
    ["fmt-commander", "Commander"],
    ["fmt-pauper", "Pauper"],
    ["fmt-oathbreaker", "Oathbreaker"],
    ["fmt-legacy", "Legacy"],
  ]);

  const tables: TableSummary[] = [
    {
      id: "demo-active",
      origin: "player",
      hostAccountId: "demo-self",
      hostIsSpectator: false,
      hostUsername: "Maren",
      playMode: mode,
      visibility: "open",
      title: mode === "collection" ? "Foundations 8-Player Draft" : "Friday Standard Bo3",
      flightLabel: null,
      cardSource: mode === "collection" ? "booster_draft" : "constructed",
      tournamentStructure: mode === "collection" ? "swiss" : "single_match",
      tableProfileRevisionId: "prof-duel",
      tableProfileKey: "duel_1v1",
      formatId: mode === "collection" ? null : "fmt-standard",
      commanderBracket: null,
      targetSeats: mode === "collection" ? 8 : 2,
      minSeats: 2,
      totalRounds: mode === "collection" ? 3 : 1,
      currentRound: 0,
      allowAiBots: true,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: false,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: mode === "collection" ? 1000 : 0,
      requiredProductQty: mode === "collection" ? 3 : 0,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 21 * min).toISOString(),
      createdAt: new Date(now - 9 * min).toISOString(),
      filledSeats: mode === "collection" ? 6 : 1,
      isHost: true,
      isMember: true,
      hasFriendInLobby: false,
      participantsPreview:
        mode === "collection"
          ? [
              { id: "p1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "demo-self", username: "Maren", isSelf: true, deckSubmitted: true },
              { id: "p2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u2", username: "Dax", isSelf: false, deckSubmitted: true },
              { id: "p3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u3", username: "Lin", isSelf: false, deckSubmitted: true },
              { id: "p4", seatIndex: 3, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u4", username: "Sora", isSelf: false, deckSubmitted: false },
              { id: "p5", seatIndex: 4, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u5", username: "Bram", isSelf: false, deckSubmitted: false },
              { id: "p6", seatIndex: 5, controllerKind: "ai", aiTier: "normal", teamRef: null, accountId: null, username: "Bot", isSelf: false, deckSubmitted: true },
            ]
          : [
              { id: "p1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "demo-self", username: "Maren", isSelf: true, deckSubmitted: true },
            ],
    },
    {
      id: "demo-invited",
      origin: "player",
      hostAccountId: "u-kael",
      hostIsSpectator: false,
      hostUsername: "Kael",
      playMode: mode,
      visibility: "invite_only",
      title: "Oathbreaker Kingdoms · Planechase",
      flightLabel: null,
      cardSource: "constructed",
      tournamentStructure: "multiplayer_pods",
      tableProfileRevisionId: "prof-kingdoms",
      tableProfileKey: "kingdoms",
      formatId: "fmt-oathbreaker",
      commanderBracket: null,
      targetSeats: 5,
      minSeats: 5,
      totalRounds: 1,
      currentRound: 0,
      allowAiBots: false,
      allowCustomCards: false,
      shareHostDecks: true,
      planechaseEnabled: true,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: 0,
      requiredProductQty: 0,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 24 * min).toISOString(),
      createdAt: new Date(now - 6 * min).toISOString(),
      filledSeats: 3,
      isHost: false,
      isMember: false,
      hasFriendInLobby: true,
      participantsPreview: [
        { id: "i1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-kael", username: "Kael", isSelf: false },
        { id: "i2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-nora", username: "Nora", isSelf: false },
        { id: "i3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-tessa", username: "Tessa", isSelf: false },
      ],
    },
    {
      id: "demo-friends",
      origin: "player",
      hostAccountId: "u-evie",
      hostIsSpectator: false,
      hostUsername: "Evie",
      playMode: mode,
      visibility: "friends_only",
      title: "Un-Set Chaos FFA Draft",
      flightLabel: null,
      cardSource: "booster_draft",
      tournamentStructure: "multiplayer_pods",
      tableProfileRevisionId: "prof-cmdr",
      tableProfileKey: "commander_ffa",
      formatId: null,
      commanderBracket: null,
      setName: "Un-Set Mix",
      packMixLabel: "Unfinity · Unglued · Unhinged",
      conspiracyEnabled: true,
      limitedOwnership: mode === "collection" ? "keeper" : "open_free",
      packFundingMode: mode === "collection" ? "host_funded" : "none",
      targetSeats: 4,
      minSeats: 4,
      totalRounds: 1,
      currentRound: 0,
      allowAiBots: false,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: true,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: 0,
      requiredProductQty: 3,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 19 * min).toISOString(),
      createdAt: new Date(now - 11 * min).toISOString(),
      filledSeats: 2,
      isHost: false,
      isMember: false,
      hasFriendInLobby: true,
      participantsPreview: [
        { id: "f1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-evie", username: "Evie", isSelf: false },
        { id: "f2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-milo", username: "Milo", isSelf: false },
      ],
    },
    {
      id: "demo-scheduled",
      origin: "system_scheduled",
      hostAccountId: null,
      hostIsSpectator: false,
      hostUsername: "Spellwake",
      playMode: mode,
      visibility: "open",
      title: "cEDH (Bracket 5) · Flight A",
      flightLabel: "Flight A",
      cardSource: "constructed",
      tournamentStructure: "swiss",
      tableProfileRevisionId: "prof-cmdr",
      tableProfileKey: "commander_ffa",
      formatId: "fmt-commander",
      commanderBracket: 5,
      targetSeats: 8,
      minSeats: 4,
      totalRounds: 3,
      currentRound: 0,
      allowAiBots: false,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: false,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: true,
      entryProductUnitCoins: 0,
      requiredProductQty: 0,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: mode === "collection" ? 500 : 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 14 * min).toISOString(),
      createdAt: new Date(now - 16 * min).toISOString(),
      filledSeats: 5,
      isHost: false,
      isMember: false,
      hasFriendInLobby: false,
      participantsPreview: [
        { id: "s1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-s1", username: "Rowan", isSelf: false },
        { id: "s2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-s2", username: "Juno", isSelf: false },
        { id: "s3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-s3", username: "Cyrus", isSelf: false },
        { id: "s4", seatIndex: 3, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-s4", username: "Iris", isSelf: false },
        { id: "s5", seatIndex: 4, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-s5", username: "Kip", isSelf: false },
      ],
    },
    {
      id: "demo-open-1",
      origin: "player",
      hostAccountId: "u-theo",
      hostIsSpectator: false,
      hostUsername: "Theo",
      playMode: mode,
      visibility: "open",
      title: mode === "collection" ? "Kaladesh Prerelease Sealed" : "Pauper 3-Round Swiss",
      flightLabel: null,
      cardSource: mode === "collection" ? "prerelease_sealed" : "constructed",
      tournamentStructure: "swiss",
      tableProfileRevisionId: "prof-duel",
      tableProfileKey: "duel_1v1",
      formatId: mode === "collection" ? null : "fmt-pauper",
      commanderBracket: null,
      setName: mode === "collection" ? "Kaladesh" : null,
      limitedOwnership: mode === "collection" ? "keeper" : "open_free",
      packFundingMode: mode === "collection" ? "player_funded" : "none",
      targetSeats: mode === "collection" ? 8 : 4,
      minSeats: 2,
      totalRounds: 3,
      currentRound: 0,
      allowAiBots: false,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: false,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: mode === "collection" ? 6500 : 0,
      requiredProductQty: mode === "collection" ? 1 : 0,
      prizeFeePerPlayerCoins: mode === "collection" ? 100 : 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 6 * min).toISOString(),
      createdAt: new Date(now - 24 * min).toISOString(),
      filledSeats: mode === "collection" ? 5 : 2,
      isHost: false,
      isMember: false,
      hasFriendInLobby: false,
      participantsPreview:
        mode === "collection"
          ? [
              { id: "o1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-theo", username: "Theo", isSelf: false },
              { id: "o2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-rina", username: "Rina", isSelf: false },
              { id: "o3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-cole", username: "Cole", isSelf: false },
              { id: "o4", seatIndex: 3, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-hana", username: "Hana", isSelf: false },
              { id: "o5", seatIndex: 4, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-dev", username: "Dev", isSelf: false },
            ]
          : [
              { id: "o1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-theo", username: "Theo", isSelf: false },
              { id: "o2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-rina", username: "Rina", isSelf: false },
            ],
    },
    {
      id: "demo-open-2",
      origin: "player",
      hostAccountId: "u-soren",
      hostIsSpectator: false,
      hostUsername: "Soren",
      playMode: mode,
      visibility: "open",
      title: "Emperor 3v3 · Legacy",
      flightLabel: null,
      cardSource: "constructed",
      tournamentStructure: "single_match",
      tableProfileRevisionId: "prof-emperor",
      tableProfileKey: "emperor",
      formatId: "fmt-legacy",
      commanderBracket: null,
      targetSeats: 6,
      minSeats: 6,
      totalRounds: 1,
      currentRound: 0,
      allowAiBots: false,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: false,
      rangeOfInfluence: 1,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: 0,
      requiredProductQty: 0,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 27 * min).toISOString(),
      createdAt: new Date(now - 3 * min).toISOString(),
      filledSeats: 4,
      isHost: false,
      isMember: false,
      hasFriendInLobby: false,
      participantsPreview: [
        { id: "e1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: "team_a", accountId: "u-soren", username: "Soren", isSelf: false },
        { id: "e2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: "team_a", accountId: "u-vera", username: "Vera", isSelf: false },
        { id: "e3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: "team_b", accountId: "u-orion", username: "Orion", isSelf: false },
        { id: "e4", seatIndex: 3, controllerKind: "human", aiTier: null, teamRef: "team_b", accountId: "u-lyra", username: "Lyra", isSelf: false },
      ],
    },
    {
      id: "demo-open-3",
      origin: "player",
      hostAccountId: "u-malik",
      hostIsSpectator: false,
      hostUsername: "Malik",
      playMode: mode,
      visibility: "open",
      title: "Archenemy 1v3 · Commander",
      flightLabel: null,
      cardSource: "constructed",
      tournamentStructure: "single_match",
      tableProfileRevisionId: "prof-archenemy",
      tableProfileKey: "archenemy",
      formatId: "fmt-commander",
      commanderBracket: 3,
      targetSeats: 4,
      minSeats: 4,
      totalRounds: 1,
      currentRound: 0,
      allowAiBots: true,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: false,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: 0,
      requiredProductQty: 0,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 17 * min).toISOString(),
      createdAt: new Date(now - 13 * min).toISOString(),
      filledSeats: 3,
      isHost: false,
      isMember: false,
      hasFriendInLobby: false,
      participantsPreview: [
        { id: "a1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: "archenemy", accountId: "u-malik", username: "Malik", isSelf: false },
        { id: "a2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: "allies", accountId: "u-claire", username: "Claire", isSelf: false },
        { id: "a3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: "allies", accountId: "u-zane", username: "Zane", isSelf: false },
      ],
    },
  ];

  return { tables, formats, activeLobbyId: "demo-active" };
}

export function UnifiedEventLobbyRoute({
  mode,
}: {
  mode?: EventPlayMode;
}): ReactElement {
  const { eventId } = useParams();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const { state, services } = useAccount();
  const queryClient = useQueryClient();

  const [hostDialogOpen, setHostDialogOpen] = useState(false);
  const [joinTarget, setJoinTarget] = useState<TableSummary | null>(null);
  const [submittingHost, setSubmittingHost] = useState(false);
  const [joiningId, setJoiningId] = useState<string | null>(null);
  const [leavingId, setLeavingId] = useState<string | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [sendingMessage, setSendingMessage] = useState(false);
  const [demoBotTiers, setDemoBotTiers] = useState<
    Record<string, "normal" | "advanced">
  >({});

  const modeParam = searchParams.get("mode");
  const activeMode: EventPlayMode =
    mode ?? (modeParam === "open" ? "open" : "collection");
  const isDemo = import.meta.env.DEV && searchParams.get("preview") === "demo";
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const canQueryLive = Boolean(owner && services && !isDemo);

  const formatsQuery = useQuery({
    queryKey: ["table-formats", owner?.accountId ?? "anon"],
    enabled: canQueryLive,
    staleTime: 5 * 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.formats(token, null, signal);
      if (res.status !== "success") return [];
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
      const res = await services.api.tableProfiles(token, owner.accountId, signal);
      if (res.status !== "success") return [];
      return res.data.items.map((p): TableProfileOption => ({
        id: p.id,
        key: p.key,
        minSeats: Number(p.minimumSeats) || 2,
        maxSeats: Number(p.seatCapacity) || 2,
      }));
    },
  });

  const supplyPacksQuery = useQuery({
    queryKey: ["host-table-packs", owner?.accountId ?? "anon"],
    enabled: canQueryLive && (hostDialogOpen || joinTarget !== null),
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) {
        return { packs: [] as LimitedPackOption[], hostAssets: [] as HostPrizeAssetOption[] };
      }
      const token = await ownerBearer(services, owner);
      const [shopRes, invRes] = await Promise.all([
        services.api.supplyShop(token, undefined, signal),
        services.api.inventory(token, null, signal),
      ]);
      if (shopRes.status !== "success") {
        return { packs: [] as LimitedPackOption[], hostAssets: [] as HostPrizeAssetOption[] };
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
              label: item.asset.title ?? "Sealed product",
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
          if (defRes?.status === "success") {
            for (const d of defRes.data.cards) {
              defNameById.set(d.id, d.name);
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
            hostAssets.push({
              assetDefinitionId: c.assetDefinitionId,
              label: name,
              ...(treatmentTags.length > 0 ? { treatmentTags } : {}),
              availableQuantity: c.availableQuantity,
              setCode,
              assetKind: "card",
              faceUrl,
              finish: p.finish,
              promoTypes: p.promoTypes ?? null,
              borderColor: p.borderColor ?? null,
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
            prod.packEquivalentUnits === 1;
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
          const unitCoins = Number(prod.unitQuoteCoins ?? prod.basePriceCoins) || 0;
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
        .map(
          (c): LimitedCubeOption => ({
            id: c.id,
            revisionId: c.currentRevisionId ?? "",
            name: c.name,
            cardCount: c.cardCount,
            isCommanderCube: c.isCommanderCube,
            faceArtUrl: c.faceArtUrl
              ? (toArtCropUrl(c.faceArtUrl) ?? c.faceArtUrl)
              : null,
          }),
        );
    },
  });

  const deckLibraryQuery = useDeckLibrary();
  const deckIssuesCache = useAtomValue(deckIssuesCacheAtom);
  const { data: accountSummary } = useAccountSummary();
  const tradeRestricted = !isDemo && accountSummary?.tradeRestricted === true;

  const activeSessionQuery = useQuery({
    queryKey: ["my-active-session", owner?.accountId ?? "anon"],
    enabled: canQueryLive,
    staleTime: 10_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const token = await ownerBearer(services, owner);
      const res = await services.api.readMyActiveSession(token, signal);
      return res.status === "success" ? res.data : null;
    },
  });

  const tablesListQuery = useQuery({
    queryKey: ["tables-directory", activeMode, owner?.accountId ?? "anon"],
    enabled: canQueryLive && !eventId,
    refetchInterval: 10_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.listEvents(
        token,
        { playMode: activeMode, state: "lobby", limit: 50 },
        signal,
      );
      if (res.status !== "success") return [];
      return res.data.events.map(parseTableSummary);
    },
  });

  const eventDetailQuery = useQuery({
    queryKey: ["event-detail", eventId ?? "none", owner?.accountId ?? "anon"],
    enabled: canQueryLive && Boolean(eventId),
    refetchInterval: 2_500,
    queryFn: async ({ signal }) => {
      if (!eventId || !owner || !services) return null;
      const token = await ownerBearer(services, owner);
      const res = await services.api.readEventDetail(token, eventId, signal);
      return res.status === "success" ? res.data : null;
    },
  });

  const demoData = useMemo(() => buildDemoTables(activeMode), [activeMode]);

  const formatOptions: FormatOption[] = isDemo
    ? Array.from(demoData.formats.entries()).map(([id, name]) => ({ id, name }))
    : (formatsQuery.data ?? []);

  const resolvedProfiles: TableProfileOption[] = isDemo
    ? [
        { id: "prof-cmdr", key: "commander_ffa", minSeats: 4, maxSeats: 4 },
        { id: "prof-duel", key: "duel_1v1", minSeats: 2, maxSeats: 2 },
        { id: "prof-ffa", key: "free_for_all", minSeats: 3, maxSeats: 6 },
        { id: "prof-2hg", key: "two_headed_giant", minSeats: 4, maxSeats: 4 },
        { id: "prof-3hg", key: "three_headed_giant", minSeats: 6, maxSeats: 6 },
        { id: "prof-kingdoms", key: "kingdoms", minSeats: 5, maxSeats: 6 },
        { id: "prof-emperor", key: "emperor", minSeats: 6, maxSeats: 6 },
        { id: "prof-archenemy", key: "archenemy", minSeats: 4, maxSeats: 4 },
      ]
    : (profilesQuery.data ?? []);

  const resolvedPacks: LimitedPackOption[] = isDemo
    ? [
        {
          id: "demo-pack-fdn",
          poolId: "demo-pool-fdn",
          setCode: "FDN",
          setName: "Foundations",
          title: "Foundations Play Booster",
          unitCoins: 400,
          availableQuantity: 120,
          ownedQuantity: 3,
        },
      ]
    : (supplyPacksQuery.data?.packs ?? []);

  const resolvedHostPrizeAssets: HostPrizeAssetOption[] = isDemo
    ? []
    : (supplyPacksQuery.data?.hostAssets ?? []);

  const resolvedCubes: LimitedCubeOption[] = isDemo
    ? [
        {
          id: "demo-cube-1",
          revisionId: "demo-cube-rev-1",
          name: "Vintage Powered Cube",
          cardCount: 540,
          isCommanderCube: false,
        },
      ]
    : (cubesQuery.data ?? []);

  const formatNameById = useMemo(() => {
    const map = new Map<string, string>();
    for (const fmt of formatOptions) {
      map.set(fmt.id, fmt.name);
    }
    return map;
  }, [formatOptions]);

  function invalidateTables() {
    void queryClient.invalidateQueries({ queryKey: ["tables-directory"] });
    void queryClient.invalidateQueries({ queryKey: ["my-active-session"] });
    if (eventId) {
      void queryClient.invalidateQueries({ queryKey: ["event-detail", eventId] });
    }
  }

  const ownDecks: LobbyDeckOption[] = useMemo(() => {
    if (isDemo) {
      return [
        {
          id: "demo-deck-1",
          revisionId: "demo-rev-1",
          name: "Esper Lurrus Control",
          formatId: "fmt-commander",
          formatName: "Commander",
        },
        {
          id: "demo-deck-2",
          revisionId: "demo-rev-2",
          name: "Yuriko Tempo",
          formatId: "fmt-commander",
          formatName: "Commander",
        },
        {
          id: "demo-deck-3",
          revisionId: "demo-rev-3",
          name: "Atraxa Superfriends",
          formatId: "fmt-commander",
          formatName: "Commander",
        },
      ];
    }
    const pages = deckLibraryQuery.data?.pages ?? [];
    const filterMode = eventId
      ? ((eventDetailQuery.data?.event as Record<string, unknown> | undefined)
          ?.play_mode === "open"
          ? "open"
          : "collection")
      : activeMode;
    return pages.flatMap((page) =>
      page.items
        .filter((d) => d.mode === filterMode && Boolean(d.currentRevisionId))
        .map(
          (d): LobbyDeckOption => {
            const artUrl =
              d.faceCard?.kind === "official"
                ? (toArtCropUrl(d.faceCard.artUrl) ?? d.faceCard.artUrl)
                : null;
            return {
              id: d.id,
              revisionId: d.currentRevisionId ?? d.id,
              name: d.name,
              formatId: d.format.id,
              formatName: d.format.name,
              showcaseArtUrl: artUrl,
              appearance: {
                colors: (d.colorIdentity ?? []) as readonly ManaColor[],
                faceArt: artUrl,
              },
              hasIssues: (deckIssuesCache[d.id]?.issues.length ?? 0) > 0,
            };
          },
        ),
    );
  }, [activeMode, deckIssuesCache, deckLibraryQuery.data?.pages, eventDetailQuery.data?.event, eventId, isDemo]);

  async function handleCreateTable(payload: HostTablePayload) {
    if (!owner || !services || isDemo) {
      setHostDialogOpen(false);
      navigate(`/events/demo-active${isDemo ? "?preview=demo" : ""}`);
      return;
    }
    setSubmittingHost(true);
    try {
      const token = await ownerBearer(services, owner);
      const res = await services.api.createEventLobby(token, {
        playMode: payload.playMode,
        title: payload.title,
        cardSource: payload.cardSource,
        tournamentStructure: payload.tournamentStructure,
        tableProfileRevisionId: payload.tableProfileRevisionId,
        ...(payload.formatId ? { formatId: payload.formatId } : {}),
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
        setHostDialogOpen(false);
        invalidateTables();
        navigate(`/events/${res.data.eventId}`);
      } else {
        toast.error(extractFailMessage(res, "Could not create table."));
      }
    } finally {
      setSubmittingHost(false);
    }
  }

  // Auto-navigate guests & hosts out of Table Lobby when the event transitions out of "lobby".
  const polledEventRaw = eventDetailQuery.data?.event as
    | Record<string, unknown>
    | undefined;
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
  const polledHostIsSpectator =
    polledEventRaw?.host_is_spectator === true &&
    Boolean(owner?.accountId && polledEventRaw?.host_account_id === owner.accountId);
  useEffect(() => {
    if (!eventId || isDemo || !polledEventState || polledEventState === "lobby") {
      return;
    }
    if (polledEventState === "canceled" || polledEventState === "cancelled") {
      navigate(
        polledPlayMode === "open" ? "/open-play/tables" : "/collection/tables",
        { replace: true },
      );
      return;
    }
    if (
      polledEventState === "running" &&
      polledStructure === "single_match" &&
      polledActiveMatchId
    ) {
      navigate(
        polledHostIsSpectator
          ? `/spectate/${encodeURIComponent(polledActiveMatchId)}`
          : `/match?match=${encodeURIComponent(polledActiveMatchId)}`,
        { replace: true },
      );
      return;
    }
    if (
      polledEventState === "drafting" ||
      (polledEventState === "running" &&
        (polledCardSource === "booster_draft" ||
          polledCardSource === "cube_draft"))
    ) {
      navigate(`/events/${eventId}/draft`, { replace: true });
    } else if (polledEventState === "deckbuilding") {
      navigate(`/events/${eventId}/deckbuild`, { replace: true });
    } else if (polledEventState === "running" || polledEventState === "completed") {
      navigate(`/events/${eventId}/hub`, { replace: true });
    }
  }, [
    eventId,
    isDemo,
    navigate,
    polledActiveMatchId,
    polledCardSource,
    polledEventState,
    polledHostIsSpectator,
    polledPlayMode,
    polledStructure,
  ]);

  // Live Table Lobby view (`/events/:eventId`)
  if (eventId) {
    const detail = eventDetailQuery.data;
    const rawEvent = detail?.event as Record<string, unknown> | undefined;
    const resolvedProfileKey =
      rawEvent?.table_profile_key ??
      resolvedProfiles.find((p) => p.id === rawEvent?.table_profile_revision_id)
        ?.key ??
      null;
    const participants: TableParticipantPreview[] = isDemo
      ? []
      : (detail?.participants ?? []).map(parseParticipant);
    const isHostUser = Boolean(
      owner?.accountId && rawEvent?.host_account_id === owner.accountId,
    );
    const isSeatedMember = Boolean(
      owner?.accountId &&
        participants.some((p) => p.accountId === owner.accountId),
    );
    const parsedTable: TableSummary | null = isDemo
      ? (demoData.tables.find((t) => t.id === eventId) ?? demoData.tables[0] ?? null)
      : rawEvent
        ? parseTableSummary({
            ...rawEvent,
            ...(resolvedProfileKey ? { table_profile_key: resolvedProfileKey } : {}),
            is_host: isHostUser,
            is_member: isHostUser || isSeatedMember,
          })
        : null;

    const resolvedParticipants: TableParticipantPreview[] = isDemo
      ? (parsedTable?.participantsPreview ?? []).map((p) =>
          p.controllerKind === "ai" && demoBotTiers[p.id]
            ? { ...p, aiTier: demoBotTiers[p.id]! }
            : p,
        )
      : participants;

    const lentDecks: TableLentDeck[] = isDemo
      ? []
      : (detail?.lentDecks ?? []).map(parseLentDeck);

    const prizeSlots: TablePrizeSlot[] = isDemo
      ? []
      : (detail?.prizeSlots ?? []).map(parsePrizeSlot);

    const messages: TableChatMessage[] = isDemo
      ? [
          {
            id: "demo-m1",
            senderAccountId: "u2",
            kind: "message",
            body: "Running bracket 3 tonight, good with that?",
            createdAt: new Date(Date.now() - 120_000).toISOString(),
          },
          {
            id: "demo-m2",
            senderAccountId: "demo-self",
            kind: "message",
            body: "Yep, waiting on one more seat.",
            createdAt: new Date(Date.now() - 60_000).toISOString(),
          },
        ]
      : (detail?.messages ?? []).map(parseChatMessage);

    if (!parsedTable) {
      return (
        <StageEmpty>
          <LoadingState label="Loading table…">{null}</LoadingState>
        </StageEmpty>
      );
    }

    const liveReturnPath =
      parsedTable.playMode === "open" ? "/open-play/tables" : "/collection/tables";

    async function runLobbyAction(
      actionKey: string,
      fn: (token: string) => Promise<{ status: string; data?: unknown }>,
      fallbackError: string,
      successToast?: string,
    ) {
      if (!owner || !services || isDemo) {
        if (successToast) toast.info(successToast);
        return;
      }
      setBusyAction(actionKey);
      try {
        const token = await ownerBearer(services, owner);
        const res = await fn(token);
        if (res.status === "success") {
          if (successToast) toast.success(successToast);
          invalidateTables();
        } else {
          toast.error(extractFailMessage(res, fallbackError));
        }
      } finally {
        setBusyAction(null);
      }
    }

    return (
      <TableLobbyView
        table={parsedTable}
        selfAccountId={isDemo ? "demo-self" : (owner?.accountId ?? null)}
        participants={resolvedParticipants}
        lentDecks={lentDecks}
        prizeSlots={prizeSlots}
        messages={messages}
        formatName={
          parsedTable.formatId
            ? (formatNameById.get(parsedTable.formatId) ?? null)
            : null
        }
        ownDecks={ownDecks}
        busyAction={busyAction}
        sendingMessage={sendingMessage}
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
          )
        }
        onToggleReady={(nextReady) =>
          void runLobbyAction(
            "ready",
            (token) =>
              services!.api.setEventReady(token, parsedTable.id, nextReady),
            "Could not update ready state.",
          )
        }
        onTriggerCountdown={() =>
          void runLobbyAction(
            "countdown",
            (token) =>
              services!.api.triggerEventCountdown(token, parsedTable.id, false),
            "Could not start countdown.",
          )
        }
        onCancelCountdown={() =>
          void runLobbyAction(
            "countdown",
            (token) =>
              services!.api.triggerEventCountdown(token, parsedTable.id, true),
            "Could not cancel countdown.",
          )
        }
        onStart={async () => {
          if (!owner || !services || isDemo) return;
          setBusyAction("start");
          try {
            const token = await ownerBearer(services, owner);
            const res = await services.api.startEventLobby(token, parsedTable.id);
            if (res.status === "success") {
              invalidateTables();
              const nextState = String(res.data.state ?? "");
              if (nextState === "drafting")
                navigate(`/events/${parsedTable.id}/draft`);
              else if (nextState === "deckbuilding")
                navigate(`/events/${parsedTable.id}/deckbuild`);
              else navigate(`/events/${parsedTable.id}/hub`);
            } else {
              toast.error(extractFailMessage(res, "Could not start table."));
            }
          } finally {
            setBusyAction(null);
          }
        }}
        onAddBot={() =>
          void runLobbyAction(
            "bot",
            (token) =>
              services!.api.addEventAiBotSeat(token, parsedTable.id, {
                aiTier: "normal",
              }),
            "Could not add AI bot.",
            "Basic Bot added.",
          )
        }
        onSetBotTier={async (participant, nextTier) => {
          if (!owner || !services || isDemo) {
            if (isDemo) {
              setDemoBotTiers((prev) => ({
                ...prev,
                [participant.id]: nextTier,
              }));
            }
            toast.info(
              nextTier === "advanced"
                ? "Switched to Advanced Bot."
                : "Switched to Basic Bot.",
            );
            return;
          }
          setBusyAction(`bot-tier:${participant.id}`);
          try {
            const token = await ownerBearer(services, owner);
            const kickRes = await services.api.kickEventParticipant(
              token,
              parsedTable.id,
              participant.id,
            );
            if (kickRes.status !== "success") {
              toast.error(
                extractFailMessage(kickRes, "Could not update bot tier."),
              );
              return;
            }
            const addRes = await services.api.addEventAiBotSeat(
              token,
              parsedTable.id,
              {
                aiTier: nextTier,
                ...(participant.teamRef
                  ? { teamRef: participant.teamRef }
                  : {}),
              },
            );
            if (addRes.status === "success") {
              toast.success(
                nextTier === "advanced"
                  ? "Switched to Advanced Bot."
                  : "Switched to Basic Bot.",
              );
            } else {
              toast.error(
                extractFailMessage(addRes, "Could not add updated bot seat."),
              );
            }
            invalidateTables();
          } finally {
            setBusyAction(null);
          }
        }}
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
          void runLobbyAction(
            "lend",
            (token) =>
              services!.api.setEventLentDecks(
                token,
                parsedTable.id,
                participantId,
                deckIds,
              ),
            "Could not update lent decks.",
            "Updated lent decks.",
          )
        }
        onSendMessage={async (body) => {
          if (!owner || !services || isDemo) return;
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
          } finally {
            setSendingMessage(false);
          }
        }}
        onLeave={async () => {
          if (!owner || !services || isDemo) {
            navigate(`${liveReturnPath}${isDemo ? "?preview=demo" : ""}`);
            return;
          }
          setBusyAction("leave");
          try {
            const token = await ownerBearer(services, owner);
            const res = await services.api.leaveEventLobby(token, parsedTable.id);
            if (res.status === "success") {
              toast.success("Left table.");
              invalidateTables();
              navigate(liveReturnPath);
            } else {
              toast.error(extractFailMessage(res, "Could not leave table."));
            }
          } finally {
            setBusyAction(null);
          }
        }}
        onCancel={async () => {
          if (!owner || !services || isDemo) {
            navigate(`${liveReturnPath}${isDemo ? "?preview=demo" : ""}`);
            return;
          }
          setBusyAction("cancel");
          try {
            const token = await ownerBearer(services, owner);
            const res = await services.api.cancelEventLobby(token, parsedTable.id);
            if (res.status === "success") {
              toast.success("Table canceled.");
              invalidateTables();
              navigate(liveReturnPath);
            } else {
              toast.error(extractFailMessage(res, "Could not cancel table."));
            }
          } finally {
            setBusyAction(null);
          }
        }}
      />
    );
  }

  // Tables Browser view (`/open-play/tables` or `/collection/tables`)
  const tables = isDemo ? demoData.tables : (tablesListQuery.data ?? []);
  const activeLobbyId = isDemo
    ? demoData.activeLobbyId
    : (activeSessionQuery.data?.activeSyncEvent?.eventId ??
      tables.find((t) => t.isMember)?.id ??
      null);

  async function handleConfirmJoin(
    table: TableSummary,
    payload: JoinTableConfirmPayload,
  ) {
    if (!owner || !services || isDemo) {
      setJoinTarget(null);
      navigate(`/events/${table.id}${isDemo ? "?preview=demo" : ""}`);
      return;
    }
    setJoiningId(table.id);
    try {
      const token = await ownerBearer(services, owner);
      const res = await services.api.joinEventLobby(token, table.id, {
        ...(payload.ownedPacksToUse > 0
          ? { ownedPacksToUse: payload.ownedPacksToUse }
          : {}),
        ...(payload.deckRevisionId
          ? { deckRevisionId: payload.deckRevisionId }
          : {}),
        ...(payload.poolId ? { poolId: payload.poolId } : {}),
      });
      if (res.status === "success") {
        setJoinTarget(null);
        invalidateTables();
        navigate(`/events/${table.id}`);
      } else {
        toast.error(extractFailMessage(res, "Could not join table."));
      }
    } finally {
      setJoiningId(null);
    }
  }

  async function handleLeaveFromBrowser(table: TableSummary) {
    if (!owner || !services || isDemo) return;
    setLeavingId(table.id);
    try {
      const token = await ownerBearer(services, owner);
      const res = table.isHost
        ? await services.api.cancelEventLobby(token, table.id)
        : await services.api.leaveEventLobby(token, table.id);
      if (res.status === "success") {
        toast.success(table.isHost ? "Table canceled." : "Left table.");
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
        formatNameById={formatNameById}
        activeLobbyId={activeLobbyId}
        loading={!isDemo && tablesListQuery.isLoading}
        joiningId={joiningId}
        leavingId={leavingId}
        onOpenHostDialog={() => setHostDialogOpen(true)}
        onJoinTable={(table) => {
          if (table.playMode === "open") {
            void handleConfirmJoin(table, {
              ownedPacksToUse: 0,
              deckRevisionId: null,
              poolId: null,
            });
            return;
          }
          setJoinTarget(table);
        }}
        onReturnToLobby={(table) =>
          navigate(`/events/${table.id}${isDemo ? "?preview=demo" : ""}`)
        }
        onLeaveLobby={handleLeaveFromBrowser}
      />

      <JoinTableDialog
        table={joinTarget}
        formatName={
          joinTarget?.formatId
            ? (formatNameById.get(joinTarget.formatId) ?? null)
            : null
        }
        packs={resolvedPacks}
        ownDecks={ownDecks}
        coinBalance={
          !isDemo && Number.isSafeInteger(Number(accountSummary?.wallet.available))
            ? Number(accountSummary?.wallet.available)
            : null
        }
        joining={Boolean(joinTarget && joiningId === joinTarget.id)}
        onClose={() => setJoinTarget(null)}
        onOpenDecks={(playMode) =>
          navigate(
            playMode === "open" ? "/open-play/decks" : "/collection/decks",
          )
        }
        onConfirm={(table, payload) => void handleConfirmJoin(table, payload)}
      />

      <HostTableDialog
        open={hostDialogOpen}
        mode={activeMode}
        profiles={resolvedProfiles}
        formats={formatOptions}
        packs={resolvedPacks}
        cubes={resolvedCubes}
        hostPrizeAssets={resolvedHostPrizeAssets}
        tradeRestricted={tradeRestricted}
        submitting={submittingHost}
        onClose={() => setHostDialogOpen(false)}
        onCreate={(payload) => void handleCreateTable(payload)}
      />
    </>
  );
}
