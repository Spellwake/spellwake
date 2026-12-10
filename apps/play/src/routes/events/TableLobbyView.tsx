import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { motion } from "motion/react";
import { parseAsString, useQueryState } from "nuqs";
import {
  ArrowRight,
  Check,
  ChevronLeft,
  Copy,
  EllipsisVertical,
  Plus,
  Star,
  UserPlus,
} from "@spellwake/ui/icons";
import {
  CubeBoxStill,
  DeckBoxStill,
  DEFAULT_APPEARANCE,
  type BoxAppearance,
} from "@spellwake/deck-box";
import type { EventVisibility } from "@spellwake/application-contracts";
import {
  classifyMtgjsonProductLine,
  productLineToModelKind,
  type SealedProductLine,
  type SealedProductModelKind,
} from "@spellwake/sealed-products";
import {
  ActionButton,
  ActionMenu,
  CoinAmount,
  ConfirmationDialog,
  Dialog,
  EmptyState,
  PacksIcon,
  SelectMenu,
  TabBar,
  TextField,
  toast,
  type MenuCommand,
  type SelectOption,
} from "@spellwake/ui";
import { DeckMultiSelector } from "../../components/box-multi-selector/BoxMultiSelector";
import { Portrait } from "../../account/Portrait";
import { usePublicPlayerIdentity } from "../../account/player-portrait";
import { CountdownPill } from "../../components/CountdownPill";
import { SetBadge } from "../../components/SetBadge";
import { TreatmentTagList } from "../../components/TreatmentTagList";
import { SealedPreviewStage } from "../../components/stage/SealedPreviewStage";
import { formatPrintingTreatmentTags } from "../../cosmetics/card-foils";
import { scryfallImage } from "../../data/scryfall-images";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import {
  CardZoomOverlay,
  computeCardZoomOrigin,
  computeZoomOrigin,
  StageZoomOverlay,
  type CardZoomCard,
  type CardZoomOrigin,
} from "../cards/CardZoomOverlay";
import {
  exactTimeOf,
  formatRelativeStamp,
  GROUP_GAP_MS,
  MessageBubble,
  MessageComposer,
  MessageSystemDivider,
  STAMP_GAP_MS,
} from "../messages/MessageThread";
import * as msgCss from "../messages/messages.css";
import { SealedProductStill } from "../packs/SealedProductStill";
import {
  CoinPayoutRowsView,
  medalForRank,
} from "./PrizeBreakdown";
import * as prizeCss from "./prize-breakdown.css";
import { TableSeatAvatar } from "./TableAvatar";
import {
  cardSourceLabel,
  computeCoinPayoutRows,
  effectivePrizePoolSeats,
  lobbyExpiryMs,
  resolveTablePayoutModel,
  structureLabel,
  tableProfileLabel,
  totalPrizePoolCoins,
  type TableChatMessage,
  type TableLentDeck,
  type TableParticipantPreview,
  type TablePrizeSlot,
  type TableSummary,
} from "./tables-types";
import * as s from "./table-lobby.css";

const COUNTDOWN_TOTAL_MS = 5000;

const DECK_BOX_MODEL_URL = `${import.meta.env.BASE_URL}models/deck-box-leather.glb?bend=1`;
const DECK_BOX_ARTWORK_URL = import.meta.env.BASE_URL;
const CUBE_MODEL_URL = `${import.meta.env.BASE_URL}models/cube_fatpack_box.glb`;

export interface LobbyDeckOption {
  id: string;
  revisionId: string;
  name: string;
  formatId: string | null;
  formatName: string | null;
  showcaseArtUrl?: string | null;
  appearance?: BoxAppearance;
  hasIssues?: boolean;
  lentByHost?: boolean;
}

const VISIBILITY_OPTIONS: readonly { value: EventVisibility; label: string }[] = [
  { value: "open", label: "Open" },
  { value: "friends_only", label: "Friends" },
  { value: "invite_only", label: "Private" },
];

function visibilityLabel(v: EventVisibility): string {
  if (v === "open") return "Open";
  if (v === "friends_only") return "Friends";
  return "Private";
}

function rankOrdinal(rank: number): string {
  if (rank === 1) return "1st";
  if (rank === 2) return "2nd";
  if (rank === 3) return "3rd";
  return `${rank}th`;
}

function ChatAvatar({
  accountId,
  senderName,
  onOpenProfile,
}: {
  accountId: string | null;
  senderName: string;
  onOpenProfile?: (accountId: string) => void;
}): ReactElement {
  const { portrait, sealId } = usePublicPlayerIdentity(accountId);
  if (accountId && onOpenProfile) {
    return (
      <button
        type="button"
        className={s.chatAvatarBtn}
        aria-haspopup="dialog"
        aria-label={`View ${senderName}’s profile`}
        onClick={() => onOpenProfile(accountId)}
      >
        <Portrait portrait={portrait} sealId={sealId} diameter={38} />
      </button>
    );
  }
  return <Portrait portrait={portrait} sealId={sealId} diameter={38} />;
}

export function TableLobbyView({
  table,
  selfAccountId,
  participants,
  lentDecks,
  prizeSlots = [],
  messages,
  formatName,
  ownDecks,
  busyAction,
  sendingMessage,
  onUpdateVisibility,
  onSelectDeck,
  onToggleReady,
  onTriggerCountdown,
  onCancelCountdown,
  onStart,
  onLeave,
  onCancel,
  onAddBot,
  onSetBotTier,
  onKickParticipant,
  onSwitchTeam,
  onSetLentDecks,
  onSendMessage,
}: {
  table: TableSummary;
  selfAccountId: string | null;
  participants: readonly TableParticipantPreview[];
  lentDecks: readonly TableLentDeck[];
  prizeSlots?: readonly TablePrizeSlot[];
  messages: readonly TableChatMessage[];
  formatName: string | null;
  ownDecks: readonly LobbyDeckOption[];
  busyAction: string | null;
  sendingMessage: boolean;
  onUpdateVisibility: (visibility: EventVisibility) => void;
  onSelectDeck: (deckRevisionId: string | null) => void;
  onToggleReady: (nextReady: boolean) => void;
  onTriggerCountdown: () => void;
  onCancelCountdown: () => void;
  onStart: () => void;
  onLeave: () => void;
  onCancel: () => void;
  onAddBot: () => void;
  onSetBotTier?: (
    participant: TableParticipantPreview,
    nextTier: "normal" | "advanced",
  ) => void;
  onKickParticipant: (participantId: string) => void;
  onSwitchTeam: (participantId: string, nextTeam: string) => void;
  onSetLentDecks: (participantId: string, deckIds: readonly string[]) => void;
  onSendMessage: (body: string) => void;
}): ReactElement {
  const isHost = table.isHost;
  const isSystemFlight = table.origin !== "player";
  const isConstructed = table.cardSource === "constructed";
  const isCube =
    table.cardSource === "cube_draft" || table.cardSource === "cube_sealed";
  const cubePackCount = table.cubePackCount ?? 3;
  const cubePackSize = table.cubePackSize ?? (table.isCommanderCube ? 20 : 15);
  const cubePicksPerPass =
    table.cubePicksPerPass ?? (table.isCommanderCube ? 2 : 1);
  const cubeMinDeckSize =
    table.cubeMinDeckSize ?? (table.isCommanderCube ? 60 : 40);
  const cubeStartingLife =
    table.cubeStartingLife ?? (table.isCommanderCube ? 40 : 20);
  const cubeTypeLabel = table.isCommanderCube
    ? "Commander Cube"
    : "Standard Cube";
  const cubeRulesSummary =
    table.cardSource === "cube_sealed"
      ? `${cubePackCount}×${cubePackSize} · ${cubeMinDeckSize}-card · ${cubeStartingLife} life`
      : `${cubePackCount}×${cubePackSize} · Pick ${cubePicksPerPass} · ${cubeMinDeckSize}-card · ${cubeStartingLife} life`;
  const canLend = isHost && table.playMode === "open" && isConstructed;
  const isArchenemy = table.tableProfileKey === "archenemy";
  const isTeamMode =
    table.isTwoHeadedGiant ||
    table.tableProfileKey === "two_headed_giant" ||
    table.tableProfileKey === "three_headed_giant" ||
    table.tableProfileKey === "emperor" ||
    isArchenemy;
  const isLargeTournament = table.targetSeats > 8;

  const [, setProfilePlayerId] = useQueryState("player", parseAsString);
  const openPlayerProfile = (accountId: string) => {
    void setProfilePlayerId(accountId);
  };

  const [sideTab, setSideTab] = useState<"chat" | "rules">("chat");
  const [lastSeenMsgCount, setLastSeenMsgCount] = useState(messages.length);
  const [search, setSearch] = useState("");
  const [chatDraft, setChatDraft] = useState("");
  const [confirmExit, setConfirmExit] = useState(false);
  const [inviteOpen, setInviteOpen] = useState(false);
  const [lendTarget, setLendTarget] = useState<TableParticipantPreview | null>(
    null,
  );
  const [lendSelection, setLendSelection] = useState<Set<string>>(new Set());
  const openSealedZoom = (
    el: HTMLElement,
    pack: {
      setCode: string;
      setName: string;
      title: string;
      productLine: SealedProductLine;
      modelKind: SealedProductModelKind;
    },
  ) => {
    setZoomedSealed({
      ...pack,
      origin: computeZoomOrigin(el.getBoundingClientRect(), {
        aspectRatio: 1,
        maxWidth: 500,
      }),
    });
  };

  const renderPackTile = (pack: (typeof packBreakdown.guaranteed)[number]) => (
    <div key={pack.key} className={s.lobbyPackCard}>
      <span className={s.lobbyPackQtyCorner}>×{pack.quantity}</span>
      <button
        type="button"
        className={s.packStillButton}
        aria-label={`Inspect ${pack.title}`}
        onClick={(e) =>
          openSealedZoom(e.currentTarget, {
            setCode: pack.setCode,
            setName: pack.setName,
            title: pack.title,
            productLine: pack.productLine,
            modelKind: pack.modelKind,
          })
        }
      >
        <SealedProductStill
          className={s.packStillBox}
          setCode={pack.setCode}
          setName={pack.setName}
          title={pack.title}
          productLine={pack.productLine}
          modelKind={pack.modelKind}
        />
      </button>
      <span className={s.packMiniName} title={pack.title}>
        {pack.title}
      </span>
    </div>
  );

  const [zoomedCard, setZoomedCard] = useState<{
    card: CardZoomCard;
    origin: CardZoomOrigin;
  } | null>(null);
  const [zoomedSealed, setZoomedSealed] = useState<{
    setCode: string;
    setName: string;
    title: string;
    productLine: SealedProductLine;
    modelKind: SealedProductModelKind;
    origin: CardZoomOrigin;
  } | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const autoStartedRef = useRef(false);
  const chatScrollRef = useRef<HTMLDivElement>(null);

  const countdownEndMs = table.countdownEndsAt
    ? Date.parse(table.countdownEndsAt)
    : null;
  const isCountingDown =
    countdownEndMs !== null && Number.isFinite(countdownEndMs);
  const remainingCountdownMs = isCountingDown
    ? Math.max(0, countdownEndMs - nowMs)
    : 0;
  const remainingCountdownSec = Math.ceil(remainingCountdownMs / 1000);
  const progressPct = isCountingDown
    ? Math.max(
        0,
        Math.min(
          100,
          ((COUNTDOWN_TOTAL_MS - remainingCountdownMs) / COUNTDOWN_TOTAL_MS) *
            100,
        ),
      )
    : 0;

  useEffect(() => {
    const intervalMs = isCountingDown ? 100 : 1000;
    const id = window.setInterval(() => setNowMs(Date.now()), intervalMs);
    return () => window.clearInterval(id);
  }, [isCountingDown]);

  // Fire start automatically when the 5s server countdown reaches 0 (host triggers once).
  useEffect(() => {
    if (!isCountingDown) {
      autoStartedRef.current = false;
      return;
    }
    if (
      isHost &&
      remainingCountdownMs <= 0 &&
      !autoStartedRef.current &&
      table.state === "lobby"
    ) {
      autoStartedRef.current = true;
      onStart();
    }
  }, [isCountingDown, isHost, onStart, remainingCountdownMs, table.state]);

  useEffect(() => {
    if (sideTab === "chat") {
      setLastSeenMsgCount(messages.length);
      const el = chatScrollRef.current;
      if (el) el.scrollTop = el.scrollHeight;
    }
  }, [messages.length, sideTab]);

  const unreadChat = sideTab !== "chat" && messages.length > lastSeenMsgCount;

  const selfParticipant = useMemo(
    () =>
      participants.find(
        (p) => p.isSelf || (selfAccountId && p.accountId === selfAccountId),
      ) ?? null,
    [participants, selfAccountId],
  );

  // Eligible decks for the local player: own format-matching decks + host-lent decks (Open Play)
  const eligibleDecks = useMemo<LobbyDeckOption[]>(() => {
    const ownFiltered = ownDecks.filter(
      (d) => !table.formatId || !d.formatId || d.formatId === table.formatId,
    );
    const lentForSelf = selfParticipant
      ? lentDecks
          .filter((ld) => ld.participantId === selfParticipant.id)
          .map(
            (ld): LobbyDeckOption => ({
              id: ld.deckId,
              revisionId: ld.deckRevisionId,
              name: `${ld.deckName} (Lent by ${table.hostUsername})`,
              formatId: table.formatId,
              formatName,
              lentByHost: true,
            }),
          )
      : [];
    const seen = new Set(ownFiltered.map((d) => d.revisionId));
    return [
      ...ownFiltered,
      ...lentForSelf.filter((ld) => !seen.has(ld.revisionId)),
    ];
  }, [
    formatName,
    lentDecks,
    ownDecks,
    selfParticipant,
    table.formatId,
    table.hostUsername,
  ]);

  const deckOptions = useMemo<SelectOption[]>(
    () =>
      eligibleDecks.map((d) => {
        const appearance: BoxAppearance = d.appearance ?? {
          ...DEFAULT_APPEARANCE,
          faceArt: d.showcaseArtUrl ?? null,
        };
        return {
          value: d.revisionId,
          label: d.name,
          disabled: Boolean(d.hasIssues),
          leading: (
            <DeckBoxStill
              appearance={appearance}
              modelUrl={DECK_BOX_MODEL_URL}
              artworkUrl={DECK_BOX_ARTWORK_URL}
              className={s.boxOptionStill}
            />
          ),
          ...(d.hasIssues
            ? {
                trailing: <span className={s.deckOptionIssue}>Issues</span>,
              }
            : {}),
        };
      }),
    [eligibleDecks],
  );

  const selectedDeckRevId = selfParticipant?.deckRevisionId ?? "";

  // Auto-select first valid eligible deck once on mount if seated in Constructed with none selected.
  const autoPickedDeckRef = useRef(false);
  useEffect(() => {
    const firstValid = eligibleDecks.find((d) => !d.hasIssues);
    if (
      !autoPickedDeckRef.current &&
      isConstructed &&
      selfParticipant &&
      !selfParticipant.deckRevisionId &&
      firstValid
    ) {
      autoPickedDeckRef.current = true;
      onSelectDeck(firstValid.revisionId);
    }
  }, [eligibleDecks, isConstructed, onSelectDeck, selfParticipant]);

  const lentCountByParticipant = useMemo(() => {
    const map = new Map<string, string[]>();
    for (const ld of lentDecks) {
      const list = map.get(ld.participantId) ?? [];
      list.push(ld.deckId);
      map.set(ld.participantId, list);
    }
    return map;
  }, [lentDecks]);

  const filteredParticipants = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return participants;
    return participants.filter((p) => p.username.toLowerCase().includes(q));
  }, [participants, search]);

  const filledCount = participants.length;
  const openSeats = Math.max(0, table.targetSeats - filledCount);
  const minSeatsRequired = Math.max(2, table.minSeats);
  const readyCount = participants.filter(
    (p) => p.controllerKind === "ai" || Boolean(p.isReady),
  ).length;
  const unreadyCount = Math.max(0, filledCount - readyCount);
  const allSeatedReady = filledCount > 0 && unreadyCount === 0;
  const hasMinPlayers = filledCount >= minSeatsRequired;
  const selfIsReady = Boolean(selfParticipant?.isReady);
  const canReadySelf = Boolean(
    selfParticipant && (!isConstructed || Boolean(selectedDeckRevId)),
  );
  const canStartNow =
    isHost &&
    !isSystemFlight &&
    hasMinPlayers &&
    allSeatedReady &&
    table.state === "lobby";

  const startsMs = table.startsAt ? Date.parse(table.startsAt) : null;
  const expiresMs = lobbyExpiryMs(table);
  const prizePoolCoins = totalPrizePoolCoins(table);
  const hasPrizes = prizeSlots.length > 0 || prizePoolCoins > 0;

  const senderNameByAccountId = useMemo(() => {
    const map = new Map<string, string>();
    if (table.hostAccountId) map.set(table.hostAccountId, table.hostUsername);
    for (const p of participants) {
      if (p.accountId) map.set(p.accountId, p.username);
    }
    return map;
  }, [participants, table.hostAccountId, table.hostUsername]);

  function openLendDialog(participant: TableParticipantPreview) {
    setLendTarget(participant);
    setLendSelection(new Set(lentCountByParticipant.get(participant.id) ?? []));
  }

  function handleCopyInviteLink() {
    const url = `${window.location.origin}/events/${table.id}`;
    void navigator.clipboard?.writeText(url).then(
      () => toast.success("Invite link copied."),
      () => toast.error("Could not copy invite link."),
    );
  }

  function handleSendChat() {
    const trimmed = chatDraft.trim();
    if (!trimmed) return;
    onSendMessage(trimmed);
    setChatDraft("");
  }

  function commandsForParticipant(
    p: TableParticipantPreview,
    isSelf: boolean,
  ): MenuCommand[] {
    const cmds: MenuCommand[] = [];
    const lentCount = lentCountByParticipant.get(p.id)?.length ?? 0;
    if (canLend && p.controllerKind === "human" && !isSelf) {
      cmds.push({
        id: "lend",
        label: "Lend deck",
        ...(lentCount > 0 ? { badge: String(lentCount) } : {}),
      });
    }
    if (isHost && p.controllerKind === "ai" && onSetBotTier) {
      cmds.push({
        id: "toggle-bot-tier",
        label:
          p.aiTier === "advanced"
            ? "Switch to Basic Bot"
            : "Switch to Advanced Bot",
      });
    }
    if (isHost && !isSelf) {
      cmds.push({
        id: "kick",
        label: p.controllerKind === "ai" ? "Remove bot" : "Kick",
        danger: true,
      });
    }
    return cmds;
  }

  const headerMetaLine = [
    table.playMode === "open" ? "Open Play" : "Collection",
    isConstructed
      ? [
          formatName ?? "Constructed",
          table.commanderBracket !== null ? `B${table.commanderBracket}` : null,
        ]
          .filter(Boolean)
          .join(" · ")
      : cardSourceLabel(table.cardSource),
    tableProfileLabel(table.tableProfileKey),
    structureLabel(table.tournamentStructure, table.totalRounds),
  ]
    .filter(Boolean)
    .join(" · ");

  const canClickOpenToAddBot = isHost && table.allowAiBots && !isSystemFlight;
  const medallionCols =
    table.targetSeats <= 4 ? "2" : table.targetSeats <= 6 ? "3" : undefined;
  const seatDensity = isLargeTournament
    ? "compact"
    : !isTeamMode && table.targetSeats <= 4
      ? "roomy"
      : undefined;
  const seatAvatarDiameter =
    seatDensity === "roomy" ? 136 : seatDensity === "compact" ? 84 : 108;

  // Resolve visual pack assets being drafted / opened in Limited (multi-pack mix or single set),
  // aggregating duplicate pack entries and splitting into guaranteed (`floor(qty / seats)`)
  // and shuffled pool (`qty % seats`) packs.
  const isSealedEvent =
    table.cardSource === "sealed_deck" ||
    table.cardSource === "prerelease_sealed" ||
    table.cardSource === "cube_sealed";
  const defaultPacksPerPlayer = isSealedEvent ? 6 : 3;
  const packBreakdown = useMemo(() => {
    type PackVisual = {
      key: string;
      setCode: string;
      setName: string;
      title: string;
      quantity: number;
      totalQuantity: number;
      productLine: SealedProductLine;
      modelKind: SealedProductModelKind;
    };
    const empty = {
      guaranteed: [] as PackVisual[],
      randomPool: [] as PackVisual[],
      guaranteedCountPerPlayer: 0,
      randomTotalPacks: 0,
      randomCountPerPlayer: 0,
      totalPodPacks: 0,
    };
    if (isConstructed || isCube) return empty;
    const seats = Math.max(1, table.targetSeats);
    const resolveModel = (
      title: string,
      productLine: string | null,
      modelKind: string | null,
    ) => {
      const line =
        (productLine as SealedProductLine | null) ??
        classifyMtgjsonProductLine(undefined, undefined, title);
      const model =
        (modelKind as SealedProductModelKind | null) ??
        productLineToModelKind(line);
      return { line, model };
    };

    const rawEntries: Array<{
      key: string;
      setCode: string;
      setName: string;
      title: string;
      podQuantity: number;
      productLine: SealedProductLine;
      modelKind: SealedProductModelKind;
    }> = [];

    if (table.packMix && table.packMix.length > 0) {
      const byKey = new Map<string, (typeof rawEntries)[number]>();
      for (const entry of table.packMix) {
        const key = entry.sealedProductId || `${entry.setCode}:${entry.title}`;
        const existing = byKey.get(key);
        if (existing) {
          existing.podQuantity += Math.max(1, entry.quantity);
        } else {
          const { line, model } = resolveModel(
            entry.title,
            entry.productLine,
            entry.physicalModelKind,
          );
          const item = {
            key,
            setCode: entry.setCode,
            setName: entry.setName ?? entry.title,
            title: entry.title,
            podQuantity: Math.max(1, entry.quantity),
            productLine: line,
            modelKind: model,
          };
          byKey.set(key, item);
          rawEntries.push(item);
        }
      }
    } else if (table.setCode) {
      const title =
        table.requiredProductTitle ||
        table.setName ||
        cardSourceLabel(table.cardSource);
      const { line, model } = resolveModel(
        title,
        table.requiredProductLine ?? null,
        table.requiredProductModelKind ?? null,
      );
      const perPlayer = Math.max(
        1,
        table.requiredProductQty > 0
          ? table.requiredProductQty
          : defaultPacksPerPlayer,
      );
      rawEntries.push({
        key: table.requiredSealedProductId ?? table.setCode,
        setCode: table.setCode.toUpperCase(),
        setName: table.setName ?? title,
        title,
        podQuantity: perPlayer * seats,
        productLine: line,
        modelKind: model,
      });
    }

    const guaranteed: PackVisual[] = [];
    const randomPool: PackVisual[] = [];
    for (const item of rawEntries) {
      const perSeat = Math.floor(item.podQuantity / seats);
      const rem = item.podQuantity % seats;
      if (perSeat > 0) {
        guaranteed.push({
          key: `${item.key}-g`,
          setCode: item.setCode,
          setName: item.setName,
          title: item.title,
          quantity: perSeat,
          totalQuantity: perSeat * seats,
          productLine: item.productLine,
          modelKind: item.modelKind,
        });
      }
      if (rem > 0) {
        randomPool.push({
          key: `${item.key}-r`,
          setCode: item.setCode,
          setName: item.setName,
          title: item.title,
          quantity: rem,
          totalQuantity: rem,
          productLine: item.productLine,
          modelKind: item.modelKind,
        });
      }
    }

    const guaranteedCountPerPlayer = guaranteed.reduce(
      (sum, p) => sum + p.quantity,
      0,
    );
    const randomTotalPacks = randomPool.reduce((sum, p) => sum + p.quantity, 0);
    const randomCountPerPlayer = Math.floor(randomTotalPacks / seats);
    const totalPodPacks = rawEntries.reduce((sum, p) => sum + p.podQuantity, 0);
    return {
      guaranteed,
      randomPool,
      guaranteedCountPerPlayer,
      randomTotalPacks,
      randomCountPerPlayer,
      totalPodPacks,
    };
  }, [
    defaultPacksPerPlayer,
    isConstructed,
    isCube,
    table.cardSource,
    table.packMix,
    table.requiredProductLine,
    table.requiredProductModelKind,
    table.requiredProductQty,
    table.requiredProductTitle,
    table.requiredSealedProductId,
    table.setCode,
    table.setName,
    table.targetSeats,
  ]);
  const hasPackAssets =
    packBreakdown.guaranteed.length > 0 || packBreakdown.randomPool.length > 0;

  function renderMedallion(p: TableParticipantPreview): ReactElement {
    const isSelf =
      p.isSelf || Boolean(selfAccountId && p.accountId === selfAccountId);
    const seatIsHost =
      Boolean(p.accountId) && p.accountId === table.hostAccountId;
    const seatReady = p.controllerKind === "ai" || Boolean(p.isReady);
    const lentCount = lentCountByParticipant.get(p.id)?.length ?? 0;
    const missingDeck =
      isConstructed && p.controllerKind === "human" && !p.deckSubmitted;
    const cmds = commandsForParticipant(p, isSelf);

    const showLentCorner = canLend && !isSelf && lentCount > 0;
    const canViewProfile = Boolean(p.accountId && p.controllerKind === "human");
    const displayName = isSelf
      ? "You"
      : p.controllerKind === "ai"
        ? p.aiTier === "advanced"
          ? "Advanced Bot"
          : "Basic Bot"
        : p.username;
    const profileLabel = isSelf
      ? "View your public profile"
      : `View ${p.username}’s profile`;

    return (
      <div
        key={p.id}
        className={s.seatMedallion}
        data-self={isSelf ? "true" : undefined}
        data-density={seatDensity}
      >
        {(cmds.length > 0 || seatIsHost || showLentCorner) && (
          <div className={s.seatCornerTopRight}>
            {seatIsHost && (
              <span className={s.seatHostCorner}>
                <Star size={11} fill="currentColor" aria-hidden="true" />
                <span>Host</span>
              </span>
            )}

            {showLentCorner && (
              <span className={s.seatLentCorner}>Lent deck</span>
            )}

            {cmds.length > 0 && (
              <div className={s.seatMedallionMenu}>
                <ActionMenu
                  label={`Actions for ${p.username}`}
                  trigger={
                    <button
                      type="button"
                      className={s.seatMenuTrigger}
                      aria-label={`Actions for ${p.username}`}
                    >
                      <EllipsisVertical size={16} aria-hidden="true" />
                    </button>
                  }
                  commands={cmds}
                  onCommand={(cmdId) => {
                    if (cmdId === "lend") openLendDialog(p);
                    else if (cmdId === "toggle-bot-tier" && onSetBotTier) {
                      onSetBotTier(
                        p,
                        p.aiTier === "advanced" ? "normal" : "advanced",
                      );
                    } else if (cmdId === "kick") onKickParticipant(p.id);
                  }}
                />
              </div>
            )}
          </div>
        )}

        {canViewProfile && p.accountId ? (
          <button
            type="button"
            className={s.seatProfileAvatarBtn}
            aria-haspopup="dialog"
            aria-label={profileLabel}
            onClick={() => openPlayerProfile(p.accountId!)}
          >
            <TableSeatAvatar
              accountId={p.accountId}
              isBot={false}
              diameter={seatAvatarDiameter}
              interactive3D="preview"
            />
          </button>
        ) : (
          <TableSeatAvatar
            accountId={p.accountId}
            isBot={p.controllerKind === "ai"}
            diameter={seatAvatarDiameter}
            interactive3D="preview"
          />
        )}

        {canViewProfile && p.accountId ? (
          <button
            type="button"
            className={s.seatProfileNameBtn}
            aria-haspopup="dialog"
            aria-label={profileLabel}
            onClick={() => openPlayerProfile(p.accountId!)}
          >
            {displayName}
          </button>
        ) : (
          <span className={s.seatMedallionName}>{displayName}</span>
        )}

        <div className={s.seatMedallionBadges}>
          {missingDeck && <span className={s.seatWarningTag}>No deck</span>}
          {!missingDeck && (
            <span
              className={s.statusPill}
              data-ready={seatReady ? "true" : undefined}
            >
              {seatReady && (
                <Check
                  size={12}
                  className={s.readyCheckIcon}
                  aria-hidden="true"
                />
              )}
              <span>{seatReady ? "Ready" : "Not ready"}</span>
            </span>
          )}
        </div>
      </div>
    );
  }

  function renderOpenMedallion(key: string, remainingCount?: number): ReactElement {
    if (!canClickOpenToAddBot) {
      return (
        <div
          key={key}
          className={s.seatMedallionOpenStatic}
          data-density={seatDensity}
        >
          <span className={s.seatOpenMedallionIcon} aria-hidden="true">
            <Plus size={18} />
          </span>
          <span className={s.seatOpenLabel}>Open</span>
          {remainingCount !== undefined && remainingCount > 1 && (
            <span className={s.seatOpenSub}>{remainingCount} open</span>
          )}
        </div>
      );
    }
    return (
      <button
        key={key}
        type="button"
        className={s.seatMedallionOpen}
        data-density={seatDensity}
        disabled={busyAction === "bot" || isCountingDown}
        onClick={onAddBot}
      >
        <span className={s.seatOpenMedallionIcon} aria-hidden="true">
          <Plus size={18} />
        </span>
        <span className={s.seatOpenLabel}>Add bot</span>
        {remainingCount !== undefined && remainingCount > 1 && (
          <span className={s.seatOpenSub}>{remainingCount} open</span>
        )}
      </button>
    );
  }

  const teamGroups = useMemo(() => {
    if (!isTeamMode) return [];
    if (isArchenemy) {
      const allArch = participants.filter((p) => p.teamRef === "archenemy");
      const allAllies = participants.filter((p) => p.teamRef !== "archenemy");
      const arch = filteredParticipants.filter(
        (p) => p.teamRef === "archenemy",
      );
      const allies = filteredParticipants.filter(
        (p) => p.teamRef !== "archenemy",
      );
      return [
        {
          key: "archenemy",
          title: "Archenemy",
          capacity: 1,
          members: arch,
          allMembers: allArch,
        },
        {
          key: "allies",
          title: "Allies",
          capacity: Math.max(1, table.targetSeats - 1),
          members: allies,
          allMembers: allAllies,
        },
      ];
    }
    const perTeam = Math.max(1, Math.ceil(table.targetSeats / 2));
    const allTeamA = participants.filter((p) => p.teamRef !== "team_b");
    const allTeamB = participants.filter((p) => p.teamRef === "team_b");
    const teamA = filteredParticipants.filter((p) => p.teamRef !== "team_b");
    const teamB = filteredParticipants.filter((p) => p.teamRef === "team_b");
    return [
      {
        key: "team_a",
        title: "Team A",
        capacity: perTeam,
        members: teamA,
        allMembers: allTeamA,
      },
      {
        key: "team_b",
        title: "Team B",
        capacity: perTeam,
        members: teamB,
        allMembers: allTeamB,
      },
    ];
  }, [filteredParticipants, isArchenemy, isTeamMode, participants, table.targetSeats]);

  return (
    <section className={s.page} aria-label={table.title}>
      {/* Top Header */}
      <header className={s.header}>
        <div className={s.headerLeft}>
          <ActionButton
            treatment="compact-form"
            icon={<ChevronLeft size={15} aria-hidden="true" />}
            onClick={() => setConfirmExit(true)}
          >
            {isHost ? "Cancel" : "Leave"}
          </ActionButton>
          <div className={s.headerTitleGroup}>
            <div className={s.headerTitleRow}>
              <h1 className={s.headerTitle}>{table.title}</h1>
              {table.flightLabel && (
                <span className={s.hostTag}>{table.flightLabel}</span>
              )}
              {table.isRanked && <span className={s.hostTag}>Ranked</span>}
            </div>
            <span className={s.headerSubtitle}>{headerMetaLine}</span>
          </div>
        </div>

        <div className={s.headerRight}>
          {isSystemFlight &&
          (expiresMs !== null ||
            (startsMs !== null && Number.isFinite(startsMs))) ? (
            <CountdownPill
              label="Starts in"
              targetMs={expiresMs ?? startsMs!}
              nowMs={nowMs}
            />
          ) : expiresMs !== null ? (
            <CountdownPill
              label="Closes in"
              targetMs={expiresMs}
              nowMs={nowMs}
            />
          ) : null}

          {!isSystemFlight && (
            <div
              className={s.visibilitySegmentedTrack}
              role="radiogroup"
              aria-label="Table visibility"
              data-disabled={!isHost || busyAction === "visibility" ? "true" : undefined}
            >
              {VISIBILITY_OPTIONS.map((opt, idx) => {
                const active = table.visibility === opt.value;
                const locked = !isHost || busyAction === "visibility";
                return (
                  <button
                    key={opt.value}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    tabIndex={locked ? -1 : active ? 0 : -1}
                    className={s.visibilitySegmentedBtn}
                    disabled={locked}
                    onKeyDown={(e) => {
                      if (locked) return;
                      let nextIdx = -1;
                      if (e.key === "ArrowRight" || e.key === "ArrowDown") {
                        nextIdx = (idx + 1) % VISIBILITY_OPTIONS.length;
                      } else if (e.key === "ArrowLeft" || e.key === "ArrowUp") {
                        nextIdx =
                          (idx - 1 + VISIBILITY_OPTIONS.length) %
                          VISIBILITY_OPTIONS.length;
                      }
                      if (nextIdx >= 0) {
                        e.preventDefault();
                        const nextOpt = VISIBILITY_OPTIONS[nextIdx]!;
                        onUpdateVisibility(nextOpt.value);
                        const buttons =
                          e.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>(
                            '[role="radio"]',
                          );
                        buttons?.[nextIdx]?.focus();
                      }
                    }}
                    onClick={() => {
                      if (!active) onUpdateVisibility(opt.value);
                    }}
                  >
                    {active && (
                      <motion.span
                        layoutId={`table-visibility-pill-${table.id}`}
                        className={s.visibilitySegmentedPill}
                        transition={{
                          type: "spring",
                          stiffness: 520,
                          damping: 38,
                        }}
                        aria-hidden="true"
                      />
                    )}
                    <span className={s.visibilitySegmentedLabel}>
                      {opt.label}
                    </span>
                  </button>
                );
              })}
            </div>
          )}

          <ActionButton
            treatment="compact-form"
            icon={<UserPlus size={14} aria-hidden="true" />}
            onClick={() => setInviteOpen(true)}
          >
            Invite
          </ActionButton>
        </div>
      </header>

      {/* Main Split-Stage Grid */}
      <div className={s.split}>
        <div className={s.leftColumn}>
          <section className={s.boardCard} aria-label="Table seats">
            <div className={s.boardHeader}>
              <div className={s.boardTitleGroup}>
                <span className={s.boardTitle}>Seats</span>
                <span className={s.boardCount}>
                  {filledCount} / {table.targetSeats}
                </span>
              </div>
              {isLargeTournament && (
                <div className={s.rosterSearchWrap}>
                  <TextField
                    label="Search players"
                    hideLabel
                    treatment="compact-form"
                    type="search"
                    placeholder="Search…"
                    value={search}
                    onValueChange={setSearch}
                  />
                </div>
              )}
            </div>

            <div
              className={s.medallionStage}
              data-large={isLargeTournament ? "true" : undefined}
            >
              {isTeamMode ? (
                <div className={s.teamsGrid}>
                  {teamGroups.map((group) => {
                    const selfInGroup =
                      selfParticipant &&
                      group.allMembers.some((m) => m.id === selfParticipant.id);
                    const groupOpen = Math.max(
                      0,
                      group.capacity - group.allMembers.length,
                    );
                    const collapseTeamOpen = isLargeTournament && groupOpen > 1;
                    return (
                      <div key={group.key} className={s.teamContainer}>
                        <div className={s.teamContainerHeader}>
                          <span className={s.teamContainerTitle}>
                            {group.title} · {group.allMembers.length} /{" "}
                            {group.capacity}
                          </span>
                          {selfParticipant && !selfInGroup && groupOpen > 0 && (
                            <ActionButton
                              treatment="compact-form"
                              disabled={
                                busyAction === `team:${selfParticipant.id}` ||
                                isCountingDown
                              }
                              onClick={() =>
                                onSwitchTeam(selfParticipant.id, group.key)
                              }
                            >
                              Join
                            </ActionButton>
                          )}
                        </div>
                        <div
                          className={s.teamMedallionGrid}
                          data-stack={group.capacity <= 3 ? "true" : undefined}
                        >
                          {group.members.map((m) => renderMedallion(m))}
                          {!search.trim() &&
                            groupOpen > 0 &&
                            (collapseTeamOpen
                              ? renderOpenMedallion(
                                  `${group.key}-open`,
                                  groupOpen,
                                )
                              : Array.from({ length: groupOpen }, (_, i) =>
                                  renderOpenMedallion(`${group.key}-open-${i}`),
                                ))}
                        </div>
                      </div>
                    );
                  })}
                </div>
              ) : (
                <div className={s.medallionGrid} data-cols={medallionCols}>
                  {filteredParticipants.map((p) => renderMedallion(p))}
                  {!search.trim() &&
                    openSeats > 0 &&
                    (isLargeTournament
                      ? renderOpenMedallion("open-collapsed", openSeats)
                      : Array.from({ length: openSeats }, (_, i) =>
                          renderOpenMedallion(`open-${i}`),
                        ))}
                </div>
              )}
            </div>

            {/* Docked Loadout & Zero-Shift Action / 5s Countdown Bar */}
            <div className={s.footerBar}>
              {(table.hostIsSpectator && isHost) ||
              (!selfParticipant && isConstructed) ? (
                <div className={s.loadoutLeft}>
                  <span className={s.loadoutLabel}>
                    {table.hostIsSpectator && isHost
                      ? "Spectating as Host"
                      : "Spectating"}
                  </span>
                </div>
              ) : isConstructed ? (
                <div className={s.loadoutLeft}>
                  <div className={s.deckSelectWrap}>
                    <SelectMenu
                      label="Deck"
                      searchable
                      searchPlaceholder="Search decks…"
                      placeholder="Select a deck…"
                      value={selectedDeckRevId}
                      options={deckOptions}
                      disabled={busyAction === "deck" || isCountingDown}
                      onValueChange={(revId) => onSelectDeck(revId)}
                    />
                  </div>
                </div>
              ) : isCube ? (
                <div className={s.loadoutLeft}>
                  <CubeBoxStill
                    faceArt={table.cubeFaceArtUrl ?? null}
                    modelUrl={CUBE_MODEL_URL}
                    className={s.cubeDockStill}
                  />
                  <div className={s.limitedSummaryText}>
                    <span className={s.limitedTitle}>
                      {table.cubeName ?? cardSourceLabel(table.cardSource)}
                    </span>
                    <span className={s.limitedSub}>
                      {[
                        table.cubeCardCount
                          ? `${table.cubeCardCount} cards`
                          : null,
                        cubeTypeLabel,
                        table.cardSource === "cube_sealed"
                          ? `${cubePackCount}×${cubePackSize} sealed`
                          : `${cubePackCount}×${cubePackSize} (pick ${cubePicksPerPass})`,
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </span>
                  </div>
                </div>
              ) : (
                <div className={s.loadoutLeft}>
                  {hasPackAssets ? (
                    <>
                      <div className={s.dockPackStrip}>
                        {packBreakdown.guaranteed.slice(0, 3).map((pack) => (
                          <button
                            key={pack.key}
                            type="button"
                            className={s.dockPackThumbBtn}
                            aria-label={`Inspect ${pack.title}`}
                            title={`${pack.quantity}× ${pack.title} guaranteed per player`}
                            onClick={(e) => {
                              setZoomedSealed({
                                setCode: pack.setCode,
                                setName: pack.setName,
                                title: pack.title,
                                productLine: pack.productLine,
                                modelKind: pack.modelKind,
                                origin: computeZoomOrigin(
                                  e.currentTarget.getBoundingClientRect(),
                                  { aspectRatio: 1, maxWidth: 500 },
                                ),
                              });
                            }}
                          >
                            <SealedProductStill
                              className={s.packStillBox}
                              setCode={pack.setCode}
                              setName={pack.setName}
                              title={pack.title}
                              productLine={pack.productLine}
                              modelKind={pack.modelKind}
                            />
                            <span className={s.dockPackQtyBadge}>
                              ×{pack.quantity}
                            </span>
                          </button>
                        ))}
                        {packBreakdown.guaranteed.length > 0 &&
                          packBreakdown.randomPool.length > 0 && (
                            <span
                              className={s.dockPackDivider}
                              aria-hidden="true"
                            />
                          )}
                        {packBreakdown.randomPool.slice(0, 2).map((pack) => (
                          <button
                            key={pack.key}
                            type="button"
                            className={s.dockPackThumbBtn}
                            aria-label={`Inspect ${pack.title}`}
                            title={`${pack.quantity}× ${pack.title} in shuffled pool`}
                            onClick={(e) => {
                              setZoomedSealed({
                                setCode: pack.setCode,
                                setName: pack.setName,
                                title: pack.title,
                                productLine: pack.productLine,
                                modelKind: pack.modelKind,
                                origin: computeZoomOrigin(
                                  e.currentTarget.getBoundingClientRect(),
                                  { aspectRatio: 1, maxWidth: 500 },
                                ),
                              });
                            }}
                          >
                            <SealedProductStill
                              className={s.packStillBox}
                              setCode={pack.setCode}
                              setName={pack.setName}
                              title={pack.title}
                              productLine={pack.productLine}
                              modelKind={pack.modelKind}
                            />
                          </button>
                        ))}
                        {packBreakdown.randomPool.length > 2 && (
                          <span className={s.dockPackMoreBadge}>
                            +{packBreakdown.randomPool.length - 2}
                          </span>
                        )}
                      </div>
                      <div className={s.limitedSummaryText}>
                        <span className={s.limitedTitle}>
                          {packBreakdown.randomPool.length === 0
                            ? packBreakdown.guaranteed.length === 1
                              ? `${packBreakdown.guaranteed[0]!.quantity}× ${packBreakdown.guaranteed[0]!.title}`
                              : `${packBreakdown.guaranteedCountPerPlayer} packs per player`
                            : packBreakdown.guaranteed.length === 0
                              ? packBreakdown.randomCountPerPlayer > 0
                                ? `${packBreakdown.randomCountPerPlayer} random packs`
                                : `${packBreakdown.randomTotalPacks} in shuffled pool`
                              : packBreakdown.randomCountPerPlayer === 0
                                ? packBreakdown.guaranteed.length === 1
                                  ? `${packBreakdown.guaranteed[0]!.quantity}× ${packBreakdown.guaranteed[0]!.setName} + shuffled`
                                  : `${packBreakdown.guaranteedCountPerPlayer} set + shuffled`
                                : packBreakdown.guaranteed.length === 1
                                  ? `${packBreakdown.guaranteed[0]!.quantity}× ${packBreakdown.guaranteed[0]!.setName} + ${packBreakdown.randomCountPerPlayer} random`
                                  : `${packBreakdown.guaranteedCountPerPlayer} set + ${packBreakdown.randomCountPerPlayer} random`}
                        </span>
                        <span className={s.limitedSub}>
                          {packBreakdown.randomPool.length > 0
                            ? `Per player · ${packBreakdown.totalPodPacks}-pack pod pool`
                            : isSealedEvent
                              ? "Per player · Sealed pool"
                              : "Per player · Booster draft"}
                        </span>
                      </div>
                    </>
                  ) : (
                    <>
                      <span className={s.deckBoxSlot} aria-hidden="true">
                        <PacksIcon />
                      </span>
                      <div className={s.limitedSummaryText}>
                        <span className={s.limitedTitle}>
                          {table.packMixLabel ||
                            cardSourceLabel(table.cardSource)}
                        </span>
                      </div>
                    </>
                  )}
                </div>
              )}

              <div className={s.footerActions}>
                {isCountingDown ? (
                  <>
                    <span
                      className={s.footerSummary}
                      data-counting="true"
                      role="status"
                      aria-live="polite"
                    >
                      Starting in {Math.max(1, remainingCountdownSec)}s…
                    </span>
                    {(isHost || Boolean(selfParticipant)) && (
                      <ActionButton
                        treatment="compact-form"
                        pending={
                          busyAction === "countdown" || busyAction === "ready"
                        }
                        onClick={() =>
                          isHost ? onCancelCountdown() : onToggleReady(false)
                        }
                      >
                        Cancel
                      </ActionButton>
                    )}
                  </>
                ) : (
                  <>
                    {selfParticipant && (
                      <ActionButton
                        treatment="compact-form"
                        emphasis={selfIsReady ? "neutral" : "primary"}
                        pending={busyAction === "ready"}
                        disabled={!canReadySelf && !selfIsReady}
                        onClick={() => onToggleReady(!selfIsReady)}
                      >
                        {selfIsReady ? (
                          <span className={s.readyButtonContent}>
                            <Check
                              size={14}
                              className={s.readyCheckIcon}
                              aria-hidden="true"
                            />
                            <span>Ready</span>
                          </span>
                        ) : (
                          "Ready up"
                        )}
                      </ActionButton>
                    )}

                    {isHost && !isSystemFlight && (
                      <ActionButton
                        emphasis="primary"
                        treatment="form"
                        pending={
                          busyAction === "countdown" || busyAction === "start"
                        }
                        disabled={!canStartNow}
                        onClick={onTriggerCountdown}
                      >
                        <span>Start now</span>
                        <ArrowRight size={15} aria-hidden="true" />
                      </ActionButton>
                    )}
                  </>
                )}
              </div>

              {isCountingDown && (
                <div className={s.countdownTrack} aria-hidden="true">
                  <div
                    className={s.countdownFill}
                    style={{ width: `${progressPct}%` }}
                  />
                </div>
              )}
            </div>
          </section>
        </div>

        {/* Right 416px Dual-Mode Panel: Chat | Rules & Prizes */}
        <aside className={s.sidePanel} aria-label="Table tools">
          <div className={s.sideTabHeader}>
            <TabBar
              label="Table panel"
              layout="stretch"
              bordered={false}
              value={sideTab}
              onValueChange={setSideTab}
              tabs={[
                {
                  value: "chat",
                  label: "Chat",
                  dot: unreadChat ? "gold" : undefined,
                  dotLabel: unreadChat ? "Unread messages" : undefined,
                },
                {
                  value: "rules",
                  label: hasPrizes ? "Rules & Prizes" : "Rules",
                },
              ]}
            />
          </div>

          {sideTab === "chat" ? (
            <div className={s.chatPanel}>
              {messages.length === 0 ? (
                <div className={msgCss.empty}>
                  <EmptyState
                    title="No messages yet"
                    illustration="conversation"
                  />
                </div>
              ) : (
                <div ref={chatScrollRef} className={s.chatScroll}>
                  {messages.map((msg, idx) => {
                    if (msg.kind === "system") {
                      return (
                        <MessageSystemDivider key={msg.id}>
                          {msg.body}
                        </MessageSystemDivider>
                      );
                    }
                    const isMine = Boolean(
                      selfAccountId && msg.senderAccountId === selfAccountId,
                    );
                    const prev = idx > 0 ? messages[idx - 1] : null;
                    const next =
                      idx + 1 < messages.length ? messages[idx + 1] : null;
                    const currMs = Date.parse(msg.createdAt);
                    const prevMs = prev ? Date.parse(prev.createdAt) : null;
                    const nextMs = next ? Date.parse(next.createdAt) : null;
                    const showStamp =
                      prevMs === null || currMs - prevMs >= STAMP_GAP_MS;
                    const samePrev =
                      !showStamp &&
                      prev?.kind === "message" &&
                      prev.senderAccountId === msg.senderAccountId &&
                      prevMs !== null &&
                      currMs - prevMs < GROUP_GAP_MS;
                    const sameNext =
                      next?.kind === "message" &&
                      next.senderAccountId === msg.senderAccountId &&
                      nextMs !== null &&
                      nextMs - currMs < GROUP_GAP_MS;
                    const groupPos =
                      samePrev && sameNext
                        ? "middle"
                        : samePrev
                          ? "last"
                          : sameNext
                            ? "first"
                            : "solo";
                    const senderName =
                      (msg.senderAccountId
                        ? senderNameByAccountId.get(msg.senderAccountId)
                        : null) ?? "Player";

                    return (
                      <div key={msg.id}>
                        {showStamp && (
                          <MessageSystemDivider>
                            {formatRelativeStamp(msg.createdAt)}
                          </MessageSystemDivider>
                        )}
                        <MessageBubble
                          body={msg.body}
                          isMine={isMine}
                          groupPos={groupPos}
                          groupedWithNext={sameNext}
                          title={`${senderName} · ${exactTimeOf(msg.createdAt)}`}
                          avatar={
                            !isMine && !sameNext ? (
                              <ChatAvatar
                                accountId={msg.senderAccountId}
                                senderName={senderName}
                                onOpenProfile={openPlayerProfile}
                              />
                            ) : undefined
                          }
                        />
                      </div>
                    );
                  })}
                </div>
              )}

              <MessageComposer
                label="Message table"
                placeholder="Message table…"
                value={chatDraft}
                maxLength={500}
                canSubmit={chatDraft.trim().length > 0}
                isSending={sendingMessage}
                onChange={setChatDraft}
                onSend={handleSendChat}
              />
            </div>
          ) : (
            <div className={s.rulesBody}>
              {packBreakdown.guaranteed.length > 0 && (
                <div className={s.rulesSection}>
                  <span className={s.rulesSectionTitle}>
                    {packBreakdown.randomPool.length > 0
                      ? "Guaranteed per player"
                      : isSealedEvent
                        ? "Sealed Pool"
                        : "Draft Packs"}
                  </span>
                  <div className={s.lobbyPackGrid}>
                    {packBreakdown.guaranteed.map(renderPackTile)}
                  </div>
                </div>
              )}

              {packBreakdown.randomPool.length > 0 && (
                <div className={s.rulesSection}>
                  <span className={s.rulesSectionTitle}>
                    Shuffled pool · {packBreakdown.randomTotalPacks} packs
                    {packBreakdown.randomCountPerPlayer > 0
                      ? ` (${packBreakdown.randomCountPerPlayer} per player)`
                      : ""}
                  </span>
                  <div className={s.lobbyPackGrid}>
                    {packBreakdown.randomPool.map(renderPackTile)}
                  </div>
                </div>
              )}

              {isCube && table.cubeName && (
                <div className={s.rulesSection}>
                  <span className={s.rulesSectionTitle}>Cube</span>
                  <div className={s.cubeShowcaseCard}>
                    <CubeBoxStill
                      faceArt={table.cubeFaceArtUrl ?? null}
                      modelUrl={CUBE_MODEL_URL}
                      className={s.cubeShowcaseStill}
                    />
                    <div className={s.cubeShowcaseInfo}>
                      <span className={s.cubeShowcaseName} title={table.cubeName}>
                        {table.cubeName}
                      </span>
                      <span className={s.limitedSub}>
                        {[
                          table.cubeCardCount
                            ? `${table.cubeCardCount} cards`
                            : null,
                          cubeTypeLabel,
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </span>
                      <span className={s.limitedSub}>{cubeRulesSummary}</span>
                    </div>
                  </div>
                </div>
              )}

              {hasPrizes && (() => {
                const payoutModel = resolveTablePayoutModel(table);
                const payoutSeats = effectivePrizePoolSeats(table);
                const coinRows = computeCoinPayoutRows({
                  prizePoolCoins,
                  targetSeats: payoutSeats,
                  payoutModel,
                  groupTiedRanks: true,
                });
                const isVariableSystemSwiss =
                  isSystemFlight && payoutModel === "swiss_place";
                const houseBonus = table.systemHouseBonusCoins ?? 0;
                const prizeHeaderMeta =
                  prizePoolCoins <= 0 ? null : isVariableSystemSwiss ? (
                    houseBonus > 0 ? (
                      <>
                        <span>{payoutSeats} players · +</span>
                        <img
                          src={COIN_ICON_SRC}
                          alt="Coins"
                          className={prizeCss.prizeMetaCoinIcon}
                        />
                        <span>{houseBonus.toLocaleString()} / player</span>
                      </>
                    ) : (
                      <span>{payoutSeats} players</span>
                    )
                  ) : payoutModel === "record_pod" ||
                    payoutModel === "pod_winner" ||
                    payoutModel === "team_winner" ? (
                    <span>{payoutSeats}-player pod</span>
                  ) : null;
                const sortedSlots = [...prizeSlots].sort(
                  (a, b) => a.targetRank - b.targetRank,
                );

                return (
                  <div className={s.rulesSection}>
                    <div className={prizeCss.prizeHeader}>
                      <span className={s.rulesSectionTitle}>Prizes</span>
                      {prizeHeaderMeta && (
                        <span className={prizeCss.prizeMeta}>
                          {prizeHeaderMeta}
                        </span>
                      )}
                    </div>
                    <div className={s.lobbyPrizeList}>
                      {sortedSlots.map((slot) => {
                        if (slot.assetKind === "coin") {
                          return (
                            <div key={slot.id} className={s.lobbyPrizeRow}>
                              <span
                                className={prizeCss.prizeBadge}
                                data-medal={medalForRank(slot.targetRank)}
                              >
                                {rankOrdinal(slot.targetRank)}
                              </span>
                              <CoinAmount
                                amount={slot.quantity}
                                iconSrc={COIN_ICON_SRC}
                                className={s.lobbyPrizeCoinValue}
                              />
                            </div>
                          );
                        }
                        const faceUrl = slot.externalPrintingRef
                          ? scryfallImage(
                              slot.externalPrintingRef,
                              "normal",
                            )
                          : null;
                        const tags =
                          slot.assetKind === "card"
                            ? formatPrintingTreatmentTags({
                                finish: slot.finish,
                                promoTypes: slot.promoTypes,
                                frameEffects: slot.frameEffects,
                                borderColor: slot.borderColor,
                                fullArt: slot.fullArt,
                              })
                            : [];
                        const sealedLine =
                          slot.assetKind === "sealed_product"
                            ? ((slot.productLine as SealedProductLine | null) ??
                              classifyMtgjsonProductLine(
                                undefined,
                                undefined,
                                slot.label,
                              ))
                            : null;
                        const sealedModel = sealedLine
                          ? ((slot.physicalModelKind as SealedProductModelKind | null) ??
                            productLineToModelKind(sealedLine))
                          : null;
                        return (
                          <div key={slot.id} className={s.lobbyPrizeRow}>
                            <span
                              className={prizeCss.prizeBadge}
                              data-medal={medalForRank(slot.targetRank)}
                            >
                              {rankOrdinal(slot.targetRank)}
                            </span>
                            {slot.assetKind === "card" && faceUrl ? (
                              <button
                                type="button"
                                className={s.lobbyPrizeThumbBtn}
                                aria-label={`Inspect ${slot.label}`}
                                onClick={(e) => {
                                  setZoomedCard({
                                    card: {
                                      url: faceUrl,
                                      name: slot.label,
                                      finish: slot.finish,
                                      promoTypes: slot.promoTypes,
                                      borderColor:
                                        slot.borderColor as CardZoomCard["borderColor"],
                                      squareCorners: slot.squareCorners,
                                    },
                                    origin: computeCardZoomOrigin(
                                      e.currentTarget.getBoundingClientRect(),
                                    ),
                                  });
                                }}
                              >
                                <img
                                  src={faceUrl}
                                  alt=""
                                  className={s.lobbyPrizeThumbImg}
                                />
                              </button>
                            ) : slot.assetKind === "sealed_product" &&
                              sealedLine &&
                              sealedModel &&
                              slot.setCode ? (
                              <button
                                type="button"
                                className={s.lobbyPrizeThumbBtn}
                                aria-label={`Inspect ${slot.label}`}
                                onClick={(e) =>
                                  openSealedZoom(e.currentTarget, {
                                    setCode: slot.setCode!,
                                    setName: slot.setName ?? slot.label,
                                    title: slot.label,
                                    productLine: sealedLine,
                                    modelKind: sealedModel,
                                  })
                                }
                              >
                                <SealedProductStill
                                  className={s.packStillBox}
                                  setCode={slot.setCode}
                                  setName={slot.setName ?? slot.label}
                                  title={slot.label}
                                  productLine={sealedLine}
                                  modelKind={sealedModel}
                                />
                              </button>
                            ) : slot.setCode ? (
                              <SetBadge
                                setCode={slot.setCode}
                                setName={slot.setName ?? slot.label}
                                size="sm"
                              />
                            ) : null}
                            <div className={s.lobbyPrizeInfo}>
                              <span
                                className={s.lobbyPrizeName}
                                title={slot.label}
                              >
                                {slot.label}
                              </span>
                              {tags.length > 0 && (
                                <TreatmentTagList tags={tags} />
                              )}
                            </div>
                            <span className={s.lobbyPrizeQty}>
                              ×{slot.quantity}
                            </span>
                          </div>
                        );
                      })}
                      <CoinPayoutRowsView
                        rows={coinRows}
                        showCoins
                        showSharePercent={isVariableSystemSwiss}
                      />
                    </div>
                  </div>
                );
              })()}

              <div className={s.rulesSection}>
                <span className={s.rulesSectionTitle}>Table Rules</span>
                <dl className={s.rulesLedger}>
                  <div className={s.rulesRow}>
                    <dt className={s.rulesKey}>Mode</dt>
                    <dd className={s.rulesVal}>
                      {table.playMode === "open"
                        ? "Open Play"
                        : "Collection Play"}
                    </dd>
                  </div>
                  <div className={s.rulesRow}>
                    <dt className={s.rulesKey}>
                      {isConstructed ? "Format" : "Event"}
                    </dt>
                    <dd className={s.rulesVal}>
                      {isConstructed
                        ? [
                            formatName ?? "Constructed",
                            table.commanderBracket !== null
                              ? `B${table.commanderBracket}`
                              : null,
                          ]
                            .filter(Boolean)
                            .join(" · ")
                        : cardSourceLabel(table.cardSource)}
                    </dd>
                  </div>
                  <div className={s.rulesRow}>
                    <dt className={s.rulesKey}>Structure</dt>
                    <dd className={s.rulesVal}>
                      {[
                        tableProfileLabel(table.tableProfileKey),
                        structureLabel(
                          table.tournamentStructure,
                          table.totalRounds,
                        ),
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </dd>
                  </div>
                  {(table.planechaseEnabled ||
                    table.rangeOfInfluence !== null ||
                    table.hostIsSpectator) && (
                    <div className={s.rulesRow}>
                      <dt className={s.rulesKey}>Modifiers</dt>
                      <dd className={s.rulesVal}>
                        {[
                          table.planechaseEnabled ? "Planechase" : null,
                          table.rangeOfInfluence !== null
                            ? `Range ${table.rangeOfInfluence}`
                            : null,
                          table.hostIsSpectator ? "Host spectates" : null,
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </dd>
                    </div>
                  )}
                </dl>
              </div>
            </div>
          )}
        </aside>
      </div>

      {/* Invite Dialog */}
      <Dialog
        open={inviteOpen}
        onClose={() => setInviteOpen(false)}
        title="Invite to table"
      >
        <div className={s.hostModalBody}>
          <ActionButton
            emphasis="primary"
            treatment="form"
            icon={<Copy size={15} aria-hidden="true" />}
            onClick={handleCopyInviteLink}
          >
            Copy invite link
          </ActionButton>
          <span className={s.modalHint}>
            Visibility: {visibilityLabel(table.visibility)}
          </span>
        </div>
      </Dialog>

      {/* Open Play Per-Seat Deck Lending Dialog */}
      <Dialog
        open={lendTarget !== null}
        onClose={() => setLendTarget(null)}
        title={lendTarget ? `Lend deck to ${lendTarget.username}` : "Lend deck"}
      >
        <div className={s.hostModalBody}>
          <DeckMultiSelector
            label={
              lendTarget
                ? `Select decks to lend to ${lendTarget.username}`
                : "Select decks to lend"
            }
            decks={ownDecks.filter(
              (d) =>
                !table.formatId || !d.formatId || d.formatId === table.formatId,
            )}
            selectedIds={lendSelection}
            onChange={(nextIds) => setLendSelection(new Set(nextIds))}
            emptyMessage="No eligible Open Play decks to lend"
          />
          <div className={s.modalFooter}>
            <ActionButton
              treatment="compact-form"
              onClick={() => setLendTarget(null)}
            >
              Cancel
            </ActionButton>
            <ActionButton
              emphasis="primary"
              treatment="form"
              pending={busyAction === "lend"}
              onClick={() => {
                if (!lendTarget) return;
                onSetLentDecks(lendTarget.id, Array.from(lendSelection));
                setLendTarget(null);
              }}
            >
              Save
            </ActionButton>
          </div>
        </div>
      </Dialog>

      {/* Leave / Cancel Confirmation Dialog */}
      <ConfirmationDialog
        open={confirmExit}
        title={isHost ? "Cancel this table?" : "Leave this table?"}
        description={
          isHost
            ? "All seated players return to Tables and any held entry fees or packs are released."
            : "Your seat opens up and any held entry fee or packs are released."
        }
        cancelLabel="Stay"
        confirmLabel={isHost ? "Cancel table" : "Leave table"}
        tone="danger"
        onCancel={() => setConfirmExit(false)}
        onConfirm={() => {
          setConfirmExit(false);
          if (isHost) onCancel();
          else onLeave();
        }}
      />

      {zoomedCard && (
        <CardZoomOverlay
          card={zoomedCard.card}
          origin={zoomedCard.origin}
          onClose={() => setZoomedCard(null)}
        />
      )}

      {zoomedSealed && (
        <StageZoomOverlay
          isOpen
          onClose={() => setZoomedSealed(null)}
          ariaLabel={zoomedSealed.title}
          origin={zoomedSealed.origin}
        >
          <SealedPreviewStage
            setCode={zoomedSealed.setCode}
            setName={zoomedSealed.setName}
            title={zoomedSealed.title}
            productLine={zoomedSealed.productLine}
            modelKind={zoomedSealed.modelKind}
            interactive
          />
        </StageZoomOverlay>
      )}
    </section>
  );
}
