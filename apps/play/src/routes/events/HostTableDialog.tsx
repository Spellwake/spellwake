import { useFormatName } from "../pools/pool-data";
import { OpenFormatSelector } from "../pools/CardPools";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { FormatSelector } from "../../components/FormatSelector";
import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { AnimatePresence, motion } from "motion/react";
import { ArrowRight, ArrowUpDown, ChevronDown, Lock, X } from "@spellwake/ui/icons";
import { CubeBoxStill } from "@spellwake/deck-box";
import {
  classifyMtgjsonProductLine,
  resolveSealedModelKind,
} from "@spellwake/sealed-products";
import type {
  EventCardSource,
  EventLimitedOwnership,
  EventPackFundingMode,
  EventPlayMode,
  EventTournamentStructure,
  EventVisibility,
} from "@spellwake/application-contracts";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  EmptyState,
  QuantityControl,
  RadioGroup,
  SelectMenu,
  SettingSwitch,
  TextField,
  type SelectOption,
} from "@spellwake/ui";
import { SetBadge } from "../../components/SetBadge";
import { TreatmentTagList } from "../../components/TreatmentTagList";
import { SealedProductStill } from "../packs/SealedProductStill";
import { isCommanderFormatLabel } from "../../data/commander-brackets";
import { toEventCardZoomCard } from "./event-card-inspection";
import { EventMediaZoomOverlay, useOriginZoom } from "./EventMediaZoom";
import { useAccount } from "../../auth/AccountProvider";
import { useTableBackdropArt } from "./table-backdrop";
import { TableShowcase, type ShowcaseSeat } from "./TableShowcase";
import { cardSourceLabel, tableProfileLabel } from "./tables-types";
import * as d from "./event-dialog.css";
import * as s from "./table-lobby.css";

export interface TableProfileOption {
  id: string;
  key: string;
  minSeats: number;
  maxSeats: number;
  hasMatchmaking?: boolean;
}

export interface FormatOption {
  id: string;
  name: string;
}

export interface LimitedPackOption {
  id: string;
  poolId: string;
  setCode: string;
  setName?: string | null;
  title: string;
  unitCoins: number;
  availableQuantity: number;
  ownedQuantity: number;
  /** Number of standard booster packs this product counts as (6 for a Prerelease Pack, 1 for a loose booster). */
  packEquivalent?: number;
  /** Which Limited entry pools may use this product; all Supply products remain eligible for prizes. */
  entryEligibility?: "draft_and_sealed" | "sealed_only" | "prize_only";
}


export interface LimitedCubeOption {
  id: string;
  revisionId: string;
  name: string;
  cardCount: number;
  isCommanderCube: boolean;
  faceArtUrl?: string | null;
}

export interface HostPrizeAssetOption {
  assetDefinitionId: string;
  label: string;
  treatmentTags?: readonly string[];
  availableQuantity: number;
  setCode?: string | null;
  assetKind?: "card" | "sealed_product";
  faceUrl?: string | null;
  backUrl?: string | null;
  finish?: string | null;
  collectorNumber?: string | null;
  layout?: string | null;
  typeLine?: string | null;
  promoTypes?: readonly string[] | null;
  frameEffects?: readonly string[] | null;
  borderColor?: string | null;
  fullArt?: boolean;
  squareCorners?: boolean;
}

export interface HostPrizeSlotPayload {
  targetRank: number;
  sourceKind: "supply_purchase" | "host_asset";
  poolId?: string;
  sealedProductId?: string;
  assetDefinitionId?: string;
  quantity: number;
}

export interface HostTablePayload {
  playMode: EventPlayMode;
  title: string;
  cardSource: EventCardSource;
  tournamentStructure: EventTournamentStructure;
  tableProfileRevisionId: string;
  formatId?: string;
  cardPoolId?: string;
  commanderBracket?: number;
  cubeRevisionId?: string;
  limitedOwnership?: EventLimitedOwnership;
  packFundingMode?: EventPackFundingMode;
  requiredSealedProductId?: string;
  requiredProductQty?: number;
  hostOwnedPacksToUse?: number;
  poolId?: string;
  entryProductUnitCoins?: number;
  packMix?: Array<{
    sealedProductId: string;
    setCode: string;
    setName?: string | null | undefined;
    title: string;
    quantity?: number | undefined;
  }>;
  packMixLabel?: string;
  prizeSlots?: HostPrizeSlotPayload[];
  targetSeats: number;
  totalRounds: number;
  visibility: EventVisibility;
  allowAiBots: boolean;
  hostIsSpectator: boolean;
  planechaseEnabled: boolean;
  conspiracyEnabled: boolean;
  rangeOfInfluence?: number;
  hostExtraFeeCoins: number;
}

type TopPlayMode = "constructed" | "limited";
type LimitedEventType = "booster_draft" | "sealed_deck" | "cube_draft";
type StructureChoice =
  | "single_game"
  | "swiss"
  | "single_elimination"
  | "round_robin";

const VISIBILITY_OPTIONS: readonly SelectOption[] = [
  { value: "open", label: "Open" },
  { value: "friends_only", label: "Friends" },
  { value: "invite_only", label: "Private" },
];

const LIMITED_EVENT_OPTIONS: readonly SelectOption[] = [
  { value: "booster_draft", label: "Booster Draft" },
  { value: "cube_draft", label: "Cube Draft" },
  { value: "sealed_deck", label: "Sealed Deck" },
];

const STRUCTURE_OPTIONS: readonly SelectOption[] = [
  { value: "round_robin", label: "Round Robin" },
  { value: "single_elimination", label: "Single Elimination" },
  { value: "single_game", label: "Single Game" },
  { value: "swiss", label: "Swiss" },
];

function profileSupportsTournament(profileKey: string | undefined): boolean {
  return (
    profileKey === "duel_1v1" ||
    profileKey === "two_headed_giant" ||
    profileKey === "three_headed_giant"
  );
}

function profileSupportsRoi(profileKey: string | undefined): boolean {
  return (
    profileKey === "commander_ffa" ||
    profileKey === "free_for_all" ||
    profileKey === "kingdoms"
  );
}

function isMultiplayerConstructedFormat(name: string | undefined): boolean {
  if (!name) return false;
  if (/\bduel\b/i.test(name)) return false;
  return /\b(commander|oathbreaker|predh)\b/i.test(name);
}

function isStrict1v1ConstructedFormat(name: string | undefined): boolean {
  if (!name) return false;
  return /\b(duel\s+commander|tiny\s+leaders)\b/i.test(name);
}

function isCommanderBracketFormat(name: string | undefined): boolean {
  return name ? isCommanderFormatLabel(name) : false;
}

function computedTotalRounds(
  structure: StructureChoice,
  targetSeats: number,
  profileKey: string | undefined,
): number {
  if (structure === "single_game") return 1;
  const teamSize =
    profileKey === "three_headed_giant"
      ? 3
      : profileKey === "two_headed_giant"
        ? 2
        : 1;
  const sides =
    teamSize > 1 ? Math.max(2, Math.floor(targetSeats / teamSize)) : targetSeats;
  if (structure === "swiss" || structure === "single_elimination") {
    return Math.max(1, Math.ceil(Math.log2(Math.max(2, sides))));
  }
  // Round robin: every side plays every other side once.
  return Math.max(1, sides - 1);
}

const BRACKET_OPTIONS: readonly SelectOption[] = [
  { value: "none", label: "Any bracket" },
  { value: "1", label: "B1 · Exhibition" },
  { value: "2", label: "B2 · Battlecruiser" },
  { value: "3", label: "B3 · Clash" },
  { value: "4", label: "B4 · High-Power" },
  { value: "5", label: "B5 · Unlimited" },
];

const ROI_OPTIONS: readonly SelectOption[] = [
  { value: "none", label: "Global" },
  { value: "1", label: "Range 1" },
  { value: "2", label: "Range 2" },
  { value: "3", label: "Range 3" },
];

const YES_NO_OPTIONS: readonly SelectOption[] = [
  { value: "no", label: "No" },
  { value: "yes", label: "Yes" },
];

interface DraftPrizeSlot {
  id: string;
  targetRank: number;
  sourceKind: "supply_purchase" | "host_asset";
  itemId: string;
  quantity: number;
}

function ordinalRank(rank: number): string {
  const mod100 = rank % 100;
  if (mod100 >= 11 && mod100 <= 13) return `${rank}th`;
  switch (rank % 10) {
    case 1:
      return `${rank}st`;
    case 2:
      return `${rank}nd`;
    case 3:
      return `${rank}rd`;
    default:
      return `${rank}th`;
  }
}

interface PackTrayEntry {
  id: string;
  packId: string;
  source: "collection" | "supply" | "open";
  quantity: number;
}

function profileLabel(key: string): string {
  switch (key) {
    case "duel_1v1":
      return "1v1 Duel";
    case "commander_ffa":
      return "Commander Pod";
    case "free_for_all":
      return "Free-for-All";
    case "two_headed_giant":
      return "Two-Headed Giant";
    case "three_headed_giant":
      return "Three-Headed Giant";
    case "kingdoms":
      return "Kingdoms";
    case "emperor":
      return "Emperor (3v3)";
    case "archenemy":
      return "Archenemy (1v3)";
    default:
      return tableProfileLabel(key);
  }
}

function seatOptionsFor(
  profileKey: string | undefined,
  structure: StructureChoice,
): SelectOption[] {
  if (structure === "round_robin") {
    if (profileKey === "two_headed_giant") {
      return [
        { value: "8", label: "8 seats" },
        { value: "12", label: "12 seats" },
      ];
    }
    if (profileKey === "three_headed_giant") {
      return [
        { value: "12", label: "12 seats" },
        { value: "18", label: "18 seats" },
      ];
    }
    return [
      { value: "4", label: "4 seats" },
      { value: "6", label: "6 seats" },
      { value: "8", label: "8 seats" },
    ];
  }
  if (structure === "swiss" || structure === "single_elimination") {
    if (profileKey === "two_headed_giant") {
      return [
        { value: "8", label: "8 seats" },
        { value: "16", label: "16 seats" },
        { value: "32", label: "32 seats" },
      ];
    }
    if (profileKey === "three_headed_giant") {
      return [
        { value: "12", label: "12 seats" },
        { value: "24", label: "24 seats" },
        { value: "48", label: "48 seats" },
      ];
    }
    return [
      { value: "4", label: "4 seats" },
      { value: "8", label: "8 seats" },
      { value: "16", label: "16 seats" },
      { value: "32", label: "32 seats" },
      { value: "64", label: "64 seats" },
    ];
  }
  switch (profileKey) {
    case "kingdoms":
      return [
        { value: "5", label: "5 seats" },
        { value: "6", label: "6 seats" },
      ];
    case "emperor":
      return [{ value: "6", label: "6 seats" }];
    case "archenemy":
      return [{ value: "4", label: "4 seats" }];
    case "two_headed_giant":
      return [{ value: "4", label: "4 seats" }];
    case "three_headed_giant":
      return [{ value: "6", label: "6 seats" }];
    case "duel_1v1":
      return [{ value: "2", label: "2 seats" }];
    case "commander_ffa":
      return [{ value: "4", label: "4 seats" }];
    case "teams":
    case "alternating_teams":
    case "free_for_all":
      return [
        { value: "3", label: "3 seats" },
        { value: "4", label: "4 seats" },
        { value: "5", label: "5 seats" },
        { value: "6", label: "6 seats" },
      ];
    default:
      return [
        { value: "2", label: "2 seats" },
        { value: "4", label: "4 seats" },
      ];
  }
}

function defaultSeatValueFor(
  profileKey: string | undefined,
  structure: StructureChoice,
  options: readonly SelectOption[],
): string {
  if (
    (structure === "swiss" || structure === "single_elimination") &&
    profileKey !== "two_headed_giant" &&
    profileKey !== "three_headed_giant" &&
    options.some((o) => o.value === "8")
  ) {
    return "8";
  }
  if (
    structure === "single_game" &&
    (profileKey === "free_for_all" || profileKey === "teams" || profileKey === "alternating_teams") &&
    options.some((o) => o.value === "4")
  ) {
    return "4";
  }
  return options[0]?.value ?? "4";
}

/**
 * Quiet obsidian Host Table creation modal.
 * Separates table configuration from the live lobby so rules stay locked once seated.
 */
export function HostTableDialog({
  open,
  mode,
  profiles,
  formats,
  initialFormat = null,
  initialPoolId = null,
  initialCubeId = null,
  packs,
  supplyLoading,
  retrySupply,
  cubes,
  hostPrizeAssets = [],
  tradeRestricted = false,
  submitting,
  onClose,
  onCreate,
}: {
  open: boolean;
  mode: EventPlayMode;
  profiles: readonly TableProfileOption[];
  formats: readonly FormatOption[];
  /** Optional deck format name to pre-select when opened from a deck's Play dialog. */
  initialFormat?: string | null;
  initialPoolId?: string | null;
  /** Optional cube ID to pre-select when opened from the Cube Library Host button. */
  initialCubeId?: string | null;
  packs: readonly LimitedPackOption[];
  supplyLoading?: boolean;
  retrySupply?: (() => void) | undefined;
  cubes: readonly LimitedCubeOption[];
  hostPrizeAssets?: readonly HostPrizeAssetOption[];
  tradeRestricted?: boolean;
  submitting: boolean;
  onClose: () => void;
  onCreate: (payload: HostTablePayload) => void;
}): ReactElement {
  const selectableProfiles = useMemo(() => {
    // Deduplicate by profile key and prefer non-matchmaking custom revisions
    // (e.g. duel_1v1 v1 over ranked standard-ranked-bo1/bo3 revisions).
    const byKey = new Map<string, TableProfileOption>();
    for (const p of profiles) {
      if (p.key === "commander_ffa") continue;
      const existing = byKey.get(p.key);
      if (!existing || (existing.hasMatchmaking && !p.hasMatchmaking)) {
        byKey.set(p.key, p);
      }
    }
    return Array.from(byKey.values());
  }, [profiles]);
  const defaultProfile =
    selectableProfiles.find((p) => p.key === "free_for_all") ??
    selectableProfiles[0] ??
    profiles[0];
  const matchedInitialFormat = initialFormat
    ? formats.find(
        (f) => f.name.toLowerCase() === initialFormat.trim().toLowerCase(),
      )
    : undefined;
  const defaultFormat =
    matchedInitialFormat ??
    formats.find((f) => /\bcommander\b/i.test(f.name)) ??
    formats[0];
  const defaultPack = packs[0];

  const matchedInitialCube = initialCubeId
    ? cubes.find((c) => c.id === initialCubeId || c.revisionId === initialCubeId)
    : undefined;
  const [topMode, setTopMode] = useState<TopPlayMode>(
    initialCubeId ? "limited" : "constructed",
  );
  const [limitedType, setLimitedType] = useState<LimitedEventType>(
    initialCubeId ? "cube_draft" : "booster_draft",
  );
  const [title, setTitle] = useState("");
  const [hasCustomTitle, setHasCustomTitle] = useState(false);
  const [visibility, setVisibility] = useState<EventVisibility>("open");
  const [selectedPoolName, setPoolName] = useState<string | null>(null);
  const [poolId, setPoolId] = useState<string | null>(initialPoolId);
  const poolName = useFormatName({cardPoolId:poolId,cardPoolName:selectedPoolName},null);
  const [formatId, setFormatId] = useState(defaultFormat?.id ?? "");
  const [profileId, setProfileId] = useState(defaultProfile?.id ?? "");
  const [hasCustomProfile, setHasCustomProfile] = useState(false);
  const [structure, setStructure] = useState<StructureChoice>("single_game");
  const [seatsValue, setSeatsValue] = useState(
    defaultProfile?.key === "free_for_all"
      ? "4"
      : String(defaultProfile?.minSeats ?? 4),
  );
  const [packTray, setPackTray] = useState<PackTrayEntry[]>([]);
  const [selectedCubeRevId, setSelectedCubeRevId] = useState(
    matchedInitialCube?.revisionId ?? "",
  );
  const appliedInitialCubeRef = useRef<string | null>(null);
  const [prizeFee, setPrizeFee] = useState("0");
  const [prizeSlots, setPrizeSlots] = useState<DraftPrizeSlot[]>([]);
  const [commanderBracket, setCommanderBracket] = useState("none");
  const [planechaseEnabled, setPlanechaseEnabled] = useState(false);
  const [rangeOfInfluence, setRangeOfInfluence] = useState("none");
  const [hostIsSpectator, setHostIsSpectator] = useState(false);
  const [hostKeepsAll, setHostKeepsAll] = useState(false);
  const [rulesOpen, setRulesOpen] = useState(true);
  const [entryPrizesOpen, setEntryPrizesOpen] = useState(false);
  const entrySection = useRef<HTMLElement>(null);
  const revealEntry = useRef(false);
  const zoom = useOriginZoom({
    resetKey: open ? "open" : "closed",
    fallbackPortalTarget: () => entrySection.current?.closest("dialog") ?? null,
  });

  useToastFeedback(
    open &&
      topMode === "limited" &&
      limitedType !== "cube_draft" &&
      packTray.length === 0 &&
      !supplyLoading &&
      Boolean(retrySupply)
      ? [
          {
            id: "host-table-supply-load-error",
            tone: "error",
            text: "Couldn’t load Supply packs.",
          },
        ]
      : [],
  );

  useEffect(() => {
    if (!open) {
      appliedInitialCubeRef.current = null;
      return;
    }
    if (!profileId && defaultProfile) {
      setProfileId(defaultProfile.id);
      setSeatsValue(
        defaultProfile.key === "free_for_all"
          ? "4"
          : String(defaultProfile.minSeats),
      );
    }
    if (!formatId && defaultFormat) {
      setFormatId(defaultFormat.id);
    }
    if (
      initialCubeId &&
      matchedInitialCube &&
      appliedInitialCubeRef.current !== initialCubeId
    ) {
      appliedInitialCubeRef.current = initialCubeId;
      setTopMode("limited");
      setLimitedType("cube_draft");
      setSelectedCubeRevId(matchedInitialCube.revisionId);
      const cardsPerSeat = matchedInitialCube.isCommanderCube ? 60 : 45;
      const maxSeats = Math.max(
        2,
        Math.floor(matchedInitialCube.cardCount / cardsPerSeat),
      );
      const targetProfileKey = matchedInitialCube.isCommanderCube
        ? "free_for_all"
        : "duel_1v1";
      const targetProfile = profiles.find((p) => p.key === targetProfileKey);
      if (targetProfile) {
        setProfileId(targetProfile.id);
      }
      const targetStructure: StructureChoice =
        !matchedInitialCube.isCommanderCube && maxSeats >= 4
          ? "swiss"
          : "single_game";
      const targetOptions = seatOptionsFor(targetProfileKey, targetStructure);
      const eligibleOptions = targetOptions.filter(
        (o) => Number(o.value) <= maxSeats,
      );
      const preferredDefault = defaultSeatValueFor(
        targetProfileKey,
        targetStructure,
        targetOptions,
      );
      const bestSeat =
        eligibleOptions.find((o) => o.value === preferredDefault)?.value ??
        eligibleOptions[eligibleOptions.length - 1]?.value ??
        targetOptions[0]?.value ??
        "4";
      setStructure(targetStructure);
      setSeatsValue(bestSeat);
    }
  }, [
    defaultFormat,
    defaultProfile,
    formatId,
    initialCubeId,
    matchedInitialCube,
    open,
    profileId,
  ]);

  const selectedProfile =
    selectableProfiles.find((p) => p.id === profileId) ?? defaultProfile;
  const selectedFormat = formats.find((f) => f.id === formatId) ?? defaultFormat;
  const selectedCube = cubes.find((c) => c.revisionId === selectedCubeRevId);
  const supportsTournament = profileSupportsTournament(selectedProfile?.key);
  const effectiveStructure: StructureChoice = supportsTournament
    ? structure
    : "single_game";
  const isMultiplayerFormat =
    topMode === "constructed" &&
    isMultiplayerConstructedFormat(selectedFormat?.name);
  const isStrict1v1Format =
    topMode === "constructed" &&
    isStrict1v1ConstructedFormat(selectedFormat?.name);
  const availableProfiles = useMemo(
    () =>
      isStrict1v1Format
        ? selectableProfiles.filter((p) => p.key === "duel_1v1")
        : selectableProfiles,
    [isStrict1v1Format, selectableProfiles],
  );
  const isCommander =
    topMode === "constructed" &&
    isCommanderBracketFormat(selectedFormat?.name);
  const supportsRoi =
    profileSupportsRoi(selectedProfile?.key) && Number(seatsValue) >= 4;

  // Reset to Single Game whenever the selected profile does not support two-sided tournaments.
  useEffect(() => {
    if (!supportsTournament && structure !== "single_game") {
      setStructure("single_game");
    }
  }, [structure, supportsTournament]);

  // Reset Range of influence whenever the selected profile/seats do not support it.
  useEffect(() => {
    if (!supportsRoi && rangeOfInfluence !== "none") {
      setRangeOfInfluence("none");
    }
  }, [rangeOfInfluence, supportsRoi]);

  const packSlotCount = limitedType === "sealed_deck" ? 6 : 3;
  const seatedCount = Math.max(2, Number(seatsValue) || 4);
  const totalEventPacks = packSlotCount * seatedCount;
  const cardsPerSeatForCube = (cube: LimitedCubeOption): number =>
    cube.isCommanderCube ? 60 : 45;
  const requiredCardsForCube = (cube: LimitedCubeOption): number =>
    seatedCount * cardsPerSeatForCube(cube);
  const selectedCubeRequiredCards = selectedCube
    ? requiredCardsForCube(selectedCube)
    : seatedCount * 45;
  const isSelectedCubeEligible = Boolean(
    selectedCube && selectedCube.cardCount >= selectedCubeRequiredCards,
  );

  // Clear selected cube if seats increase beyond what the cube can support.
  useEffect(() => {
    if (selectedCube && !isSelectedCubeEligible) {
      setSelectedCubeRevId("");
    }
  }, [isSelectedCubeEligible, selectedCube]);
  const packById = useMemo(
    () => new Map(packs.map((p) => [p.id, p])),
    [packs],
  );
  const totalTrayPacks = useMemo(
    () =>
      packTray.reduce((sum, entry) => {
        const unit = packById.get(entry.packId)?.packEquivalent ?? 1;
        return sum + entry.quantity * unit;
      }, 0),
    [packById, packTray],
  );
  const remainingPacks = Math.max(0, totalEventPacks - totalTrayPacks);

  function addPackToTray(packId: string, source: "collection" | "supply" | "open") {
    const pack = packById.get(packId);
    if (!pack) return;
    const unit = pack.packEquivalent ?? 1;
    setPackTray((prev) => {
      const currentTotal = prev.reduce(
        (s, e) => s + e.quantity * (packById.get(e.packId)?.packEquivalent ?? 1),
        0,
      );
      const roomPacks = Math.max(0, totalEventPacks - currentTotal);
      const roomItems = Math.floor(roomPacks / unit);
      if (roomItems <= 0) return prev;
      const existingIdx = prev.findIndex(
        (e) => e.packId === packId && e.source === source,
      );
      const alreadyOwnedUsed = prev
        .filter((e) => e.packId === packId && e.source === "collection")
        .reduce((s, e) => s + e.quantity, 0);
      const maxAdd =
        source === "collection"
          ? Math.max(0, Math.min(roomItems, pack.ownedQuantity - alreadyOwnedUsed))
          : roomItems;
      if (maxAdd <= 0) return prev;
      const stepChunk = unit > 1 ? 1 : packSlotCount;
      const addQty = existingIdx >= 0 ? Math.min(stepChunk, maxAdd) : maxAdd;
      if (existingIdx >= 0) {
        return prev.map((e, i) =>
          i === existingIdx ? { ...e, quantity: e.quantity + addQty } : e,
        );
      }
      return [
        ...prev,
        {
          id: `${source}-${packId}-${Date.now()}`,
          packId,
          source,
          quantity: addQty,
        },
      ];
    });
  }

  function stepTrayEntry(entryId: string, delta: number) {
    setPackTray((prev) => {
      const currentTotal = prev.reduce(
        (s, e) => s + e.quantity * (packById.get(e.packId)?.packEquivalent ?? 1),
        0,
      );
      const out: PackTrayEntry[] = [];
      for (const entry of prev) {
        if (entry.id !== entryId) {
          out.push(entry);
          continue;
        }
        const pack = packById.get(entry.packId);
        const unit = pack?.packEquivalent ?? 1;
        let nextQty = entry.quantity + delta;
        if (delta > 0) {
          const roomItems = Math.floor(
            Math.max(0, totalEventPacks - currentTotal) / unit,
          );
          const cap =
            entry.source === "collection" && pack
              ? Math.min(entry.quantity + roomItems, pack.ownedQuantity)
              : entry.quantity + roomItems;
          nextQty = Math.min(nextQty, cap);
        }
        if (nextQty > 0) {
          out.push({ ...entry, quantity: nextQty });
        }
      }
      return out;
    });
  }

  function removeTrayEntry(entryId: string) {
    setPackTray((prev) => prev.filter((e) => e.id !== entryId));
  }

  // Follow the format or cube's default game mode until the host picks one,
  // and clamp strictly 1v1 formats (Duel Commander, Tiny Leaders Reborn) to 1v1.
  useEffect(() => {
    if (availableProfiles.length === 0) return;
    if (isStrict1v1Format) {
      const duel = availableProfiles.find((p) => p.key === "duel_1v1");
      if (duel && duel.id !== profileId) {
        setProfileId(duel.id);
      }
      return;
    }
    if (hasCustomProfile) return;
    const prefersFfa =
      (topMode === "constructed" && isMultiplayerFormat) ||
      (topMode === "limited" &&
        limitedType === "cube_draft" &&
        Boolean(selectedCube?.isCommanderCube));
    const preferredKey = prefersFfa ? "free_for_all" : "duel_1v1";
    const match =
      availableProfiles.find((p) => p.key === preferredKey) ?? defaultProfile;
    if (match && match.id !== profileId) {
      setProfileId(match.id);
    }
  }, [
    availableProfiles,
    defaultProfile,
    hasCustomProfile,
    isMultiplayerFormat,
    isStrict1v1Format,
    limitedType,
    profileId,
    selectedCube?.isCommanderCube,
    topMode,
  ]);

  // Default Booster Draft and non-Commander Cube Draft to Swiss (8 seats); Sealed and Constructed to Single Game.
  useEffect(() => {
    if (topMode === "limited") {
      const cubeSupportsSwiss =
        !selectedCube ||
        (!selectedCube.isCommanderCube &&
          Math.floor(selectedCube.cardCount / 45) >= 4);
      const isStandardDraft =
        limitedType === "booster_draft" ||
        (limitedType === "cube_draft" && cubeSupportsSwiss);
      setStructure(isStandardDraft ? "swiss" : "single_game");
    } else {
      setStructure("single_game");
    }
  }, [limitedType, selectedCube?.cardCount, selectedCube?.isCommanderCube, topMode]);

  // Clamp pack tray total (and drop Sealed-only kits if switching to Booster Draft).
  useEffect(() => {
    setPackTray((prev) => {
      let budget = totalEventPacks;
      let changed = false;
      const next: PackTrayEntry[] = [];
      for (const entry of prev) {
        const pack = packById.get(entry.packId);
        const eligibility = pack?.entryEligibility ?? "draft_and_sealed";
        if (
          eligibility === "prize_only" ||
          (limitedType !== "sealed_deck" && eligibility === "sealed_only")
        ) {
          changed = true;
          continue;
        }
        const unit = pack?.packEquivalent ?? 1;
        const maxItems = Math.floor(budget / unit);
        if (maxItems <= 0) {
          changed = true;
          continue;
        }
        const kept = Math.min(entry.quantity, maxItems);
        if (kept !== entry.quantity) changed = true;
        if (kept > 0) {
          next.push(kept === entry.quantity ? entry : { ...entry, quantity: kept });
          budget -= kept * unit;
        }
      }
      return changed ? next : prev;
    });
  }, [limitedType, packById, totalEventPacks]);

  const seatOptions = useMemo(
    () => seatOptionsFor(selectedProfile?.key, effectiveStructure),
    [selectedProfile?.key, effectiveStructure],
  );
  const profileOptions = useMemo<SelectOption[]>(
    () =>
      availableProfiles
        .map((p) => ({
          value: p.id,
          label: profileLabel(p.key),
        }))
        .sort((a, b) => a.label.localeCompare(b.label)),
    [availableProfiles],
  );
  const eligibleEntryPacks = useMemo(
    () =>
      limitedType === "sealed_deck"
        ? packs.filter(
            (p) => (p.entryEligibility ?? "draft_and_sealed") !== "prize_only",
          )
        : packs.filter(
            (p) =>
              (p.entryEligibility ?? "draft_and_sealed") === "draft_and_sealed",
          ),
    [limitedType, packs],
  );
  const toSupplySelectOption = useMemo(
    () => (p: LimitedPackOption): SelectOption => ({
      value: p.id,
      label: p.title,
      keywords: `${p.setCode} ${p.setName ?? ""}`.trim(),
      leading: (
        <SetBadge
          setCode={p.setCode}
          setName={p.setName ?? p.title}
          size="sm"
        />
      ),
      ...(mode === "collection" && (p.unitCoins > 0 || p.ownedQuantity > 0)
        ? {
            trailing: (
              <span className={s.packOptionPrice}>
                {p.ownedQuantity > 0 && (
                  <span className={s.packOwnedTag}>×{p.ownedQuantity}</span>
                )}
                {p.unitCoins > 0 && (
                  <CoinAmount
                    amount={p.unitCoins}
                    iconSrc={COIN_ICON_SRC}
                    className={s.compactCoinAmount}
                  />
                )}
              </span>
            ),
          }
        : {}),
    }),
    [mode],
  );
  const packOptions = useMemo<SelectOption[]>(
    () =>
      eligibleEntryPacks
        .map(toSupplySelectOption)
        .sort((a, b) => a.label.localeCompare(b.label)),
    [eligibleEntryPacks, toSupplySelectOption],
  );
  const prizeSupplyOptions = useMemo<SelectOption[]>(
    () =>
      packs
        .map(toSupplySelectOption)
        .sort((a, b) => a.label.localeCompare(b.label)),
    [packs, toSupplySelectOption],
  );
  const collectionPackOptions = useMemo<SelectOption[]>(
    () =>
      eligibleEntryPacks
        .filter((p) => p.ownedQuantity > 0)
        .map((p) => ({
          value: p.id,
          label: p.title,
          keywords: `${p.setCode} ${p.setName ?? ""}`.trim(),
          leading: (
            <SetBadge
              setCode={p.setCode}
              setName={p.setName ?? p.title}
              size="sm"
            />
          ),
          trailing: (
            <span className={s.packOwnedTag}>×{p.ownedQuantity}</span>
          ),
        }))
        .sort((a, b) => a.label.localeCompare(b.label)),
    [eligibleEntryPacks],
  );
  const cubeOptions = useMemo<SelectOption[]>(
    () =>
      [...cubes]
        .sort((a, b) => a.name.localeCompare(b.name))
        .map((c) => {
          const needed = seatedCount * (c.isCommanderCube ? 60 : 45);
          const eligible = c.cardCount >= needed;
          return {
            value: c.revisionId,
            label: c.name,
            leading: (
              <CubeBoxStill
                faceArt={c.faceArtUrl ?? null}
                assetBaseUrl={import.meta.env.BASE_URL}
                className={s.boxOptionStill}
              />
            ),
            keywords: `${c.name} ${c.cardCount} ${c.isCommanderCube ? "commander" : ""}`.trim(),
            disabled: !eligible,
            trailing: eligible ? (
              <span className={s.cubeOptionCount}>{c.cardCount} cards</span>
            ) : (
              <span className={s.deckOptionIssue}>Issues</span>
            ),
          };
        }),
    [cubes, seatedCount],
  );

  const hostAssetById = useMemo(
    () => new Map(hostPrizeAssets.map((a) => [a.assetDefinitionId, a])),
    [hostPrizeAssets],
  );

  const hostAssetOptions = useMemo<SelectOption[]>(
    () =>
      hostPrizeAssets
        .map((a) => ({
          value: a.assetDefinitionId,
          label: a.label,
          keywords:
            `${a.setCode ?? ""} ${a.label} ${a.treatmentTags?.join(" ") ?? ""}`.trim(),
          ...(a.treatmentTags && a.treatmentTags.length > 0
            ? { secondary: <TreatmentTagList tags={a.treatmentTags} /> }
            : {}),
          ...(a.assetKind === "card" && a.faceUrl
            ? {
                leading: (
                  <img
                    src={a.faceUrl}
                    alt=""
                    aria-hidden="true"
                    className={s.optionCardThumb}
                  />
                ),
              }
            : a.setCode
              ? {
                  leading: (
                    <SetBadge setCode={a.setCode} setName={a.label} size="sm" />
                  ),
                }
              : {}),
          trailing: (
            <span className={s.packOwnedTag}>×{a.availableQuantity}</span>
          ),
        }))
        .sort((a, b) => a.label.localeCompare(b.label)),
    [hostPrizeAssets],
  );

  const resolvedPrizePayload = useMemo<HostPrizeSlotPayload[]>(() => {
    const out: HostPrizeSlotPayload[] = [];
    for (const slot of prizeSlots) {
      const qty = Math.max(1, Math.floor(slot.quantity || 1));
      const rank = Math.max(1, Math.floor(slot.targetRank || 1));
      if (slot.sourceKind === "supply_purchase" && mode === "collection") {
        const pack = packById.get(slot.itemId) ?? defaultPack;
        if (!pack) continue;
        out.push({
          targetRank: rank,
          sourceKind: "supply_purchase",
          poolId: pack.poolId,
          sealedProductId: pack.id,
          quantity: qty,
        });
      } else if (slot.sourceKind === "host_asset") {
        const asset = hostAssetById.get(slot.itemId);
        if (!asset) continue;
        out.push({
          targetRank: rank,
          sourceKind: "host_asset",
          assetDefinitionId: asset.assetDefinitionId,
          quantity: Math.min(qty, asset.availableQuantity),
        });
      }
    }
    return out;
  }, [defaultPack, hostAssetById, mode, packById, prizeSlots]);

  const supplyPrizeCost = useMemo(() => {
    let total = 0;
    for (const slot of resolvedPrizePayload) {
      if (slot.sourceKind === "supply_purchase" && slot.sealedProductId) {
        const pack = packById.get(slot.sealedProductId);
        total += (pack?.unitCoins ?? 0) * slot.quantity;
      }
    }
    return total;
  }, [packById, resolvedPrizePayload]);
  const extraEntryFeeCoins =
    mode === "collection" && !tradeRestricted
      ? Math.max(0, Math.floor(Number(prizeFee) || 0))
      : 0;

  function addPrizeItem(
    sourceKind: "supply_purchase" | "host_asset",
    itemId: string,
  ) {
    if (!itemId) return;
    setPrizeSlots((prev) => {
      if (prev.length >= 6) return prev;
      if (sourceKind === "host_asset") {
        const asset = hostAssetById.get(itemId);
        if (!asset || asset.availableQuantity <= 0) return prev;
        const used = prev
          .filter((p) => p.sourceKind === "host_asset" && p.itemId === itemId)
          .reduce((sum, p) => sum + p.quantity, 0);
        if (used >= asset.availableQuantity) return prev;
      }
      const prevRank = prev[prev.length - 1]?.targetRank ?? 1;
      const nextRank = Math.min(Math.max(1, seatedCount), Math.max(1, prevRank));
      return [
        ...prev,
        {
          id: `prize-${sourceKind}-${itemId}-${Date.now()}`,
          targetRank: nextRank,
          sourceKind,
          itemId,
          quantity: 1,
        },
      ];
    });
  }

  function sortPrizesByRank() {
    setPrizeSlots((prev) =>
      [...prev].sort((a, b) => a.targetRank - b.targetRank),
    );
  }

  function cyclePrizeRank(slotId: string) {
    const maxRank = Math.max(1, seatedCount);
    setPrizeSlots((prev) =>
      prev.map((p) =>
        p.id === slotId
          ? { ...p, targetRank: p.targetRank >= maxRank ? 1 : p.targetRank + 1 }
          : p,
      ),
    );
  }

  // Clamp prize placements if the host shrinks Seats below an existing prize's rank.
  useEffect(() => {
    const maxRank = Math.max(1, seatedCount);
    setPrizeSlots((prev) =>
      prev.some((p) => p.targetRank > maxRank)
        ? prev.map((p) =>
            p.targetRank > maxRank ? { ...p, targetRank: maxRank } : p,
          )
        : prev,
    );
  }, [seatedCount]);

  function stepPrizeQty(slotId: string, delta: number) {
    setPrizeSlots((prev) => {
      const out: DraftPrizeSlot[] = [];
      for (const p of prev) {
        if (p.id !== slotId) {
          out.push(p);
          continue;
        }
        let cap = 12;
        if (p.sourceKind === "host_asset") {
          const avail = hostAssetById.get(p.itemId)?.availableQuantity ?? 1;
          const usedElsewhere = prev
            .filter(
              (other) =>
                other.id !== p.id &&
                other.sourceKind === "host_asset" &&
                other.itemId === p.itemId,
            )
            .reduce((sum, other) => sum + other.quantity, 0);
          cap = Math.max(0, avail - usedElsewhere);
        }
        const nextQty = Math.min(cap, p.quantity + delta);
        if (nextQty > 0) {
          out.push({ ...p, quantity: nextQty });
        }
      }
      return out;
    });
  }

  function removePrizeSlot(slotId: string) {
    setPrizeSlots((prev) => prev.filter((p) => p.id !== slotId));
  }

  const suggestedTitle = useMemo(() => {
    const base =
      topMode === "constructed"
        ? ((mode === "open" ? poolName : null) ?? selectedFormat?.name ?? "Constructed")
        : limitedType === "booster_draft"
          ? "Booster Draft"
          : limitedType === "sealed_deck"
            ? "Sealed"
            : "Cube Draft";
    const parts: string[] = [];
    if (topMode === "limited" && limitedType !== "cube_draft") {
      const distinctCodes = Array.from(
        new Set(
          packTray
            .map((e) => packById.get(e.packId)?.setCode)
            .filter((c): c is string => Boolean(c)),
        ),
      );
      if (distinctCodes.length > 1) {
        parts.push(`Chaos (${distinctCodes.slice(0, 3).join("/")})`);
      } else if (distinctCodes.length === 1) {
        parts.push(distinctCodes[0]!);
      }
    }
    if (topMode === "limited" && limitedType === "cube_draft" && selectedCube) {
      parts.push(selectedCube.name);
    }
    parts.push(base);
    if (isCommander && commanderBracket !== "none") {
      parts.push(`B${commanderBracket}`);
    }
    return parts.filter(Boolean).join(" · ").slice(0, 64);
  }, [
    commanderBracket,
    isCommander,
    limitedType,
    packById,
    packTray,
    selectedCube,
    selectedFormat?.name,
    mode,
    poolName,
    topMode,
  ]);

  useEffect(() => {
    if (!hasCustomTitle) setTitle(suggestedTitle);
  }, [hasCustomTitle, suggestedTitle]);

  useEffect(() => {
    if (!seatOptions.some((o) => o.value === seatsValue) && seatOptions[0]) {
      const preferred = defaultSeatValueFor(
        selectedProfile?.key,
        effectiveStructure,
        seatOptions,
      );
      if (topMode === "limited" && limitedType === "cube_draft" && selectedCube) {
        const maxCubeSeats = Math.floor(
          selectedCube.cardCount / (selectedCube.isCommanderCube ? 60 : 45),
        );
        const fitting = seatOptions.filter((o) => Number(o.value) <= maxCubeSeats);
        const cubeBest =
          fitting.find((o) => o.value === preferred)?.value ??
          fitting[fitting.length - 1]?.value;
        if (cubeBest) {
          setSeatsValue(cubeBest);
          return;
        }
      }
      setSeatsValue(preferred);
    }
  }, [
    effectiveStructure,
    limitedType,
    seatOptions,
    seatsValue,
    selectedCube,
    selectedProfile?.key,
    topMode,
  ]);

  function handleSubmit() {
    const resolvedProfileId = selectedProfile?.id ?? "";
    if (!resolvedProfileId) return;
    const targetSeats = Math.max(
      selectedProfile?.minSeats ?? 2,
      Math.min(64, Number(seatsValue) || 4),
    );
    const fee =
      mode === "collection" && !tradeRestricted
        ? Math.max(0, Math.floor(Number(prizeFee) || 0))
        : 0;

    const resolvedStructure: EventTournamentStructure =
      effectiveStructure === "single_game" ? "single_match" : effectiveStructure;
    const resolvedRounds = computedTotalRounds(
      effectiveStructure,
      targetSeats,
      selectedProfile?.key,
    );
    const isPackLimited = topMode === "limited" && limitedType !== "cube_draft";
    const isCubeLimited = topMode === "limited" && limitedType === "cube_draft";
    const primaryTrayPack =
      (packTray[0] ? packById.get(packTray[0].packId) : undefined) ?? defaultPack;
    const basePackSlots = limitedType === "sealed_deck" ? 6 : 3;
    const resolvedQty = Math.max(
      1,
      Math.round(basePackSlots / Math.max(1, primaryTrayPack?.packEquivalent ?? 1)),
    );
    const ownedTrayTotal = packTray
      .filter((e) => e.source === "collection")
      .reduce((sum, e) => sum + e.quantity, 0);
    const supplyTrayTotal = packTray
      .filter((e) => e.source === "supply")
      .reduce((sum, e) => sum + e.quantity, 0);
    const resolvedFundingMode: EventPackFundingMode =
      mode === "collection"
        ? ownedTrayTotal > 0 && supplyTrayTotal === 0
          ? "host_funded"
          : "player_funded"
        : "none";
    const resolvedOwnership: EventLimitedOwnership =
      mode === "collection"
        ? resolvedFundingMode === "host_funded" && hostKeepsAll
          ? "host_keeps_all"
          : "keeper"
        : "open_free";
    const aggregatedTrayMap = new Map<
      string,
      { pack: LimitedPackOption; quantity: number }
    >();
    for (const entry of packTray) {
      const pack = packById.get(entry.packId);
      if (!pack) continue;
      const existing = aggregatedTrayMap.get(pack.id);
      if (existing) {
        existing.quantity += entry.quantity;
      } else {
        aggregatedTrayMap.set(pack.id, { pack, quantity: entry.quantity });
      }
    }
    const distinctTrayPacks = Array.from(aggregatedTrayMap.values());
    const mixLabel =
      distinctTrayPacks.length > 1
        ? Array.from(new Set(distinctTrayPacks.map((e) => e.pack.setCode))).join(" / ")
        : primaryTrayPack?.title;

    onCreate({
      playMode: mode,
      title: title.trim() || suggestedTitle || "New Table",
      cardSource: topMode === "constructed" ? "constructed" : limitedType,
      tournamentStructure: resolvedStructure,
      tableProfileRevisionId: resolvedProfileId,
      ...(topMode === "constructed" && selectedFormat
        ? { formatId: selectedFormat.id }
        : {}),
      ...(mode === "open" && topMode === "constructed" && poolId
        ? { cardPoolId: poolId }
        : {}),
      ...(isCommander && commanderBracket !== "none"
        ? { commanderBracket: Number(commanderBracket) }
        : {}),
      ...(isCubeLimited && selectedCube
        ? { cubeRevisionId: selectedCube.revisionId }
        : {}),
      ...(isPackLimited
        ? {
            limitedOwnership: resolvedOwnership,
            packFundingMode: resolvedFundingMode,
            ...(primaryTrayPack
              ? {
                  requiredSealedProductId: primaryTrayPack.id,
                  requiredProductQty: resolvedQty,
                  hostOwnedPacksToUse: mode === "collection" ? ownedTrayTotal : 0,
                  poolId: primaryTrayPack.poolId,
                  entryProductUnitCoins:
                    mode === "collection" ? primaryTrayPack.unitCoins : 0,
                  ...(distinctTrayPacks.length > 0
                    ? {
                        packMix: distinctTrayPacks.map(({ pack, quantity }) => ({
                          sealedProductId: pack.id,
                          setCode: pack.setCode,
                          setName: pack.setName ?? null,
                          title: pack.title,
                          quantity,
                        })),
                      }
                    : {}),
                  ...(mixLabel ? { packMixLabel: mixLabel } : {}),
                }
              : {}),
          }
        : {}),
      ...(resolvedPrizePayload.length > 0
        ? { prizeSlots: resolvedPrizePayload }
        : {}),
      targetSeats,
      totalRounds: resolvedRounds,
      visibility,
      allowAiBots: true,
      hostIsSpectator,
      planechaseEnabled,
      conspiracyEnabled: false,
      ...(supportsRoi && rangeOfInfluence !== "none"
        ? { rangeOfInfluence: Number(rangeOfInfluence) }
        : {}),
      hostExtraFeeCoins: fee,
    });
  }

  const supplyEntryBreakdown = useMemo(() => {
    const seats = Math.max(1, seatedCount);
    const supplyByPack = new Map<string, number>();
    for (const entry of packTray) {
      if (entry.source !== "supply") continue;
      supplyByPack.set(
        entry.packId,
        (supplyByPack.get(entry.packId) ?? 0) + entry.quantity,
      );
    }
    const subsidizablePacks: Array<{
      setCode: string;
      setName: string;
      count: number;
    }> = [];
    let guaranteedPackCoinsPerPlayer = 0;
    let remainderCoins = 0;
    for (const [packId, qty] of supplyByPack) {
      const pack = packById.get(packId);
      if (!pack) continue;
      const perSeat = Math.floor(qty / seats);
      const rem = qty % seats;
      if (perSeat > 0) {
        subsidizablePacks.push({
          setCode: pack.setCode,
          setName: pack.setName ?? pack.title,
          count: perSeat,
        });
        guaranteedPackCoinsPerPlayer += perSeat * pack.unitCoins;
      }
      remainderCoins += rem * pack.unitCoins;
    }
    return { subsidizablePacks, guaranteedPackCoinsPerPlayer, remainderCoins };
  }, [packById, packTray, seatedCount]);
  const isPackLimitedMode =
    topMode === "limited" && limitedType !== "cube_draft";
  const ownedTrayPackCount = packTray
    .filter((e) => e.source === "collection")
    .reduce((sum, e) => sum + e.quantity, 0);
  const supplyTrayPackCount = packTray
    .filter((e) => e.source === "supply")
    .reduce((sum, e) => sum + e.quantity, 0);
  const canHostKeepAllCards =
    mode === "collection" &&
    isPackLimitedMode &&
    ownedTrayPackCount > 0 &&
    supplyTrayPackCount === 0;
  const pooledSupplyCoins =
    (isPackLimitedMode ? supplyEntryBreakdown.remainderCoins : 0) +
    supplyPrizeCost;
  const nonPackCoinsPerPlayer =
    (mode === "collection" && pooledSupplyCoins > 0
      ? Math.ceil(pooledSupplyCoins / Math.max(1, seatedCount))
      : 0) + extraEntryFeeCoins;
  const totalEntryPerPlayer =
    (mode === "collection" && isPackLimitedMode
      ? supplyEntryBreakdown.guaranteedPackCoinsPerPlayer
      : 0) + nonPackCoinsPerPlayer;
  const quotaPct = Math.min(
    100,
    totalEventPacks > 0 ? Math.round((totalTrayPacks / totalEventPacks) * 100) : 0,
  );
  const isQuotaComplete = totalTrayPacks >= totalEventPacks;

  const missingCube =
    topMode === "limited" &&
    limitedType === "cube_draft" &&
    !isSelectedCubeEligible;
  const missingPack =
    topMode === "limited" &&
    limitedType !== "cube_draft" &&
    totalTrayPacks < totalEventPacks;

  const hasVariableSeats = seatOptions.length > 1;

  // The showcase follows the form, so the host sees the table as others will.
  const { state: accountState } = useAccount();
  const hostAccountId =
    accountState.status === "ready" ? accountState.session.accountId : null;
  const showcaseSeats: readonly ShowcaseSeat[] = hostIsSpectator
    ? []
    : [
        {
          id: "host",
          accountId: hostAccountId,
          controllerKind: "human",
          aiTier: null,
        },
      ];
  const showcasePack =
    isPackLimitedMode && packTray[0]
      ? packById.get(packTray[0].packId)
      : undefined;
  const showcaseCube =
    topMode === "limited" && limitedType === "cube_draft"
      ? selectedCube
      : undefined;
  const cardSource: EventCardSource =
    topMode === "constructed" ? "constructed" : limitedType;
  const formatLabel =
    topMode === "constructed"
      ? ((mode === "open" ? poolName : null) ??
        selectedFormat?.name ??
        "Constructed")
      : cardSourceLabel(cardSource);
  const backdropArt = useTableBackdropArt(
    open
      ? {
          cardSource,
          setCode: showcasePack?.setCode ?? null,
          title: "",
        }
      : null,
    topMode === "constructed" ? (selectedFormat?.name ?? null) : null,
  );
  const showcasePackLine = showcasePack
    ? classifyMtgjsonProductLine(undefined, undefined, showcasePack.title)
    : undefined;
  const showcasePackModel =
    showcasePack && showcasePackLine
      ? resolveSealedModelKind(showcasePackLine, showcasePack.title)
      : undefined;
  const showcaseSubject =
    showcasePack && showcasePackLine && showcasePackModel ? (
      <SealedProductStill
        eager
        fillHeight={showcasePackModel === "booster_pack"}
        className={s.packStillBox}
        setCode={showcasePack.setCode}
        setName={showcasePack.setName ?? showcasePack.title}
        title={showcasePack.title}
        productLine={showcasePackLine}
        modelKind={showcasePackModel}
      />
    ) : showcaseCube ? (
      <CubeBoxStill
        faceArt={showcaseCube.faceArtUrl ?? null}
        assetBaseUrl={import.meta.env.BASE_URL}
        className={s.packStillBox}
      />
    ) : undefined;
  const showcaseTitle = title.trim() || suggestedTitle || "New Table";
  const showcaseDetail = [
    STRUCTURE_OPTIONS.find((o) => o.value === effectiveStructure)?.label,
    `${seatedCount} seats`,
    VISIBILITY_OPTIONS.find((o) => o.value === visibility)?.label,
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <Dialog
      open={open}
      onClose={onClose}
      busy={submitting}
      chrome="bare"
      title="Create table"
      className={d.formShell}
    >
      <div className={d.split}>
        <TableShowcase
          artUrl={showcaseCube?.faceArtUrl ?? backdropArt}
          eyebrow={
            // A table named for its format need not say so twice.
            formatLabel === showcaseTitle
              ? mode === "open"
                ? "Open Play"
                : "Collection Play"
              : formatLabel
          }
          title={showcaseTitle}
          detail={showcaseDetail}
          seats={showcaseSeats}
          targetSeats={seatedCount}
          subject={showcaseSubject}
        />
        <div className={d.controls}>
          <div className={d.paneTitle} aria-hidden="true">
            Create table
          </div>
          <div className={d.scroll}>
            {/* Very top: Table name & Visibility on the same line */}
            <div className={s.nameVisibilityRow}>
              <div className={s.modalField}>
                <span className={s.modalFieldLabel}>Table name</span>
                <TextField
                  label="Table name"
                  hideLabel
                  value={title}
                  maxLength={64}
                  placeholder={suggestedTitle || "New Table"}
                  onValueChange={(next) => {
                    setTitle(next);
                    setHasCustomTitle(next.trim().length > 0);
                  }}
                />
              </div>

              <div className={s.modalField}>
                <span className={s.modalFieldLabel}>Visibility</span>
                <SelectMenu
                  label="Visibility"
                  value={visibility}
                  options={VISIBILITY_OPTIONS}
                  onValueChange={(v) => setVisibility(v as EventVisibility)}
                />
              </div>
            </div>

            {/* Mode directly underneath */}
            <RadioGroup
              treatment="segmented"
              label="Table mode"
              value={topMode}
              onValueChange={(mode) => {
                revealEntry.current = false;
                setTopMode(mode);
                // Limited needs pack or cube selection. Keep configured prizes visible.
                setEntryPrizesOpen(mode === "limited" || prizeSlots.length > 0 || Number(prizeFee) > 0);
              }}
              options={[
                { value: "constructed", label: "Constructed" },
                { value: "limited", label: "Limited" },
              ]}
            />

            {/* Container 1: Game rules */}
            <section className={s.sectionCard} aria-label="Game rules">
              <button
                type="button"
                className={s.sectionHeaderBtn}
                data-open={rulesOpen ? "true" : "false"}
                aria-expanded={rulesOpen}
                onClick={() => setRulesOpen((v) => !v)}
              >
                <span className={s.sectionTitle}>Game rules</span>
                <ChevronDown
                  size={14}
                  className={
                    rulesOpen ? s.sectionChevronOpen : s.sectionChevronClosed
                  }
                  aria-hidden="true"
                />
              </button>

              <AnimatePresence initial={false}>
                {rulesOpen && (
                  <motion.div
                    key="game-rules-body"
                    className={s.collapsibleBody}
                    initial={{ height: 0, opacity: 0 }}
                    animate={{ height: "auto", opacity: 1 }}
                    exit={{ height: 0, opacity: 0 }}
                    transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
                  >
                    <div className={s.collapsibleInner}>
                  <div className={s.modalFormGrid} data-wide-profile={selectedProfile?.key === "alternating_teams"}>
                {topMode === "constructed" ? (
                  <div className={s.modalField} style={mode === "open" ? { gridColumn: "1 / -1" } : undefined}>
                    <span className={s.modalFieldLabel}>Format</span>
                    {mode === "open" ? (
                      <OpenFormatSelector
                        formats={formats}
                        baseId={selectedFormat?.id ?? ""}
                        value={poolId}
                        onChange={(base, pool) => {
                          setFormatId(base);
                          setPoolId(pool?.id ?? null);
                          setPoolName(pool?.name ?? null);
                        }}
                      />
                    ) : (
                      <FormatSelector
                        formats={formats}
                        scope="constructed"
                        value={selectedFormat?.id ?? ""}
                        onValueChange={setFormatId}
                      />
                    )}
                  </div>
                ) : (
                  <div className={s.modalField}>
                    <span className={s.modalFieldLabel}>Limited event</span>
                    <SelectMenu
                      label="Limited event"
                      value={limitedType}
                      options={LIMITED_EVENT_OPTIONS}
                      onValueChange={(v) => setLimitedType(v as LimitedEventType)}
                    />
                  </div>
                )}

                <div className={s.modalField} style={mode === "open" && topMode === "constructed" ? { gridColumn: "1 / -1" } : undefined}>
                  <span className={s.modalFieldLabel}>Game Mode</span>
                  <SelectMenu
                    label="Game Mode"
                    searchable
                    searchPlaceholder="Search game modes…"
                    value={selectedProfile?.id ?? ""}
                    options={profileOptions}
                    onValueChange={(next) => {
                      setProfileId(next);
                      setHasCustomProfile(true);
                    }}
                  />
                </div>
              </div>

              {/* Event scale: Structure and Seats stay in a symmetrical 2-column row (rounds auto-calculated) */}
              <div className={s.modalFormGrid}>
                <div className={s.modalField}>
                  <span className={s.modalFieldLabel}>Structure</span>
                  <SelectMenu
                    label="Structure"
                    value={effectiveStructure}
                    options={STRUCTURE_OPTIONS}
                    disabled={!supportsTournament}
                    onValueChange={(v) => setStructure(v as StructureChoice)}
                  />
                </div>

                <div className={s.modalField}>
                  <span className={s.modalFieldLabel}>Seats</span>
                  <SelectMenu
                    label="Seats"
                    value={seatsValue}
                    options={seatOptions}
                    disabled={!hasVariableSeats}
                    onValueChange={setSeatsValue}
                  />
                </div>
              </div>

              {/* Permutation selectors: Commander bracket, Range of influence, Planechase */}
              <div className={s.modalFormGrid}>
                {isCommander && (
                  <div className={s.modalField}>
                    <span className={s.modalFieldLabel}>Commander bracket</span>
                    <SelectMenu
                      label="Commander bracket"
                      value={commanderBracket}
                      options={BRACKET_OPTIONS}
                      onValueChange={setCommanderBracket}
                    />
                  </div>
                )}
                {supportsRoi && (
                  <div className={s.modalField}>
                    <span className={s.modalFieldLabel}>Range of influence</span>
                    <SelectMenu
                      label="Range of influence"
                      value={rangeOfInfluence}
                      options={ROI_OPTIONS}
                      onValueChange={setRangeOfInfluence}
                    />
                  </div>
                )}
                    <div className={s.modalField}>
                      <span className={s.modalFieldLabel}>Planechase</span>
                      <SelectMenu
                        label="Planechase"
                        value={planechaseEnabled ? "yes" : "no"}
                        options={YES_NO_OPTIONS}
                        onValueChange={(v) => setPlanechaseEnabled(v === "yes")}
                      />
                    </div>
                  </div>
                    </div>
                  </motion.div>
                )}
              </AnimatePresence>
            </section>

            {/* Container 2: Entry & prizes (both Open Play and Collection Play) */}
            <section ref={entrySection} className={s.sectionCard} aria-label="Entry and prizes">
              <button
                type="button"
                className={s.sectionHeaderBtn}
                data-open={entryPrizesOpen ? "true" : "false"}
                aria-expanded={entryPrizesOpen}
                onClick={() => {
                  revealEntry.current = !entryPrizesOpen;
                  setEntryPrizesOpen(!entryPrizesOpen);
                }}
              >
                <span className={s.sectionTitle}>Entry &amp; prizes</span>
                <ChevronDown
                  size={14}
                  className={
                    entryPrizesOpen ? s.sectionChevronOpen : s.sectionChevronClosed
                  }
                  aria-hidden="true"
                />
              </button>

              <AnimatePresence initial={false}>
                {entryPrizesOpen && (
                  <motion.div
                    key="entry-prizes-body"
                    onAnimationComplete={() => {
                      if (!revealEntry.current) return;
                      revealEntry.current = false;
                      entrySection.current?.scrollIntoView({ block: "nearest" });
                    }}
                    className={s.collapsibleBody}
                    initial={{ height: 0, opacity: 0 }}
                    animate={{ height: "auto", opacity: 1 }}
                    exit={{ height: 0, opacity: 0 }}
                    transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
                  >
                    <div className={s.collapsibleInner}>

              {/* Booster packs or Cube picker lives in Entry & prizes for Limited */}
              {topMode === "limited" && limitedType === "cube_draft" && (
                <div className={s.packTrayWell}>
                  <div className={s.packTrayHeader}>
                    <span className={s.packTrayTitle}>Cube</span>
                    <span className={s.packTrayQuota}>
                      <span className={s.packTrayMuted}>
                        {selectedCubeRequiredCards}+ cards required for{" "}
                        {seatedCount} seats
                      </span>
                    </span>
                  </div>

                  <SelectMenu
                    label="Cube"
                    searchable
                    placeholder="Select a cube…"
                    searchPlaceholder="Search cubes…"
                    value={selectedCube?.revisionId ?? ""}
                    options={cubeOptions}
                    onValueChange={setSelectedCubeRevId}
                  />

                  {selectedCube ? (
                    <div className={s.cubeShowcaseSlot}>
                      <div className={s.cubeShowcaseCard}>
                        <button
                          type="button"
                          className={s.packMiniRemove}
                          aria-label={`Remove ${selectedCube.name}`}
                          onClick={() => setSelectedCubeRevId("")}
                        >
                          <X size={13} aria-hidden="true" />
                        </button>
                        <div className={s.cubeShowcaseArt} aria-hidden="true">
                          <CubeBoxStill
                            faceArt={selectedCube.faceArtUrl ?? null}
                            assetBaseUrl={import.meta.env.BASE_URL}
                            className={s.cubeShowcaseStill}
                          />
                        </div>
                        <div className={s.cubeShowcaseInfo}>
                          <span
                            className={s.cubeShowcaseName}
                            title={selectedCube.name}
                          >
                            {selectedCube.name}
                          </span>
                          <TreatmentTagList
                            tags={[
                              `${selectedCube.cardCount} cards`,
                              `Up to ${Math.floor(selectedCube.cardCount / cardsPerSeatForCube(selectedCube))} seats`,
                              ...(selectedCube.isCommanderCube
                                ? ["Commander Cube"]
                                : []),
                            ]}
                          />
                        </div>
                      </div>
                    </div>
                  ) : (
                    <div className={s.packTrayEmptyBooster}>
                      <EmptyState
                        size="compact"
                        illustration="cube"
                        title={
                          cubes.length === 0
                            ? "No cubes built yet"
                            : "Select a cube"
                        }
                      />
                    </div>
                  )}
                </div>
              )}

              {topMode === "limited" && limitedType !== "cube_draft" && (
                <div className={s.packTrayWell}>
                  <div className={s.packTrayHeader}>
                    <span className={s.packTrayTitle}>
                      Booster packs{" "}
                      <span className={s.packTrayMuted}>
                        ({seatedCount} × {packSlotCount})
                      </span>
                    </span>
                    <span
                      className={
                        isQuotaComplete ? s.packTrayQuotaDone : s.packTrayQuota
                      }
                    >
                      {totalTrayPacks}{" "}
                      <span className={s.packTrayMuted}>/ {totalEventPacks}</span>
                    </span>
                  </div>

                  <div className={s.packTrayProgressTrack}>
                    <div
                      className={
                        isQuotaComplete
                          ? s.packTrayProgressFillDone
                          : s.packTrayProgressFill
                      }
                      style={{ width: `${quotaPct}%` }}
                    />
                  </div>

                  {/* Searchable add dropdowns directly inside the imprinted tray (zero nested modals) */}
                  {mode === "collection" ? (
                    <div className={s.modalFormGrid}>
                      <SelectMenu
                        label="Add from collection"
                        searchable
                        searchPlaceholder="Search owned packs…"
                        placeholder="+ Collection"
                        value=""
                        options={collectionPackOptions}
                        disabled={remainingPacks <= 0}
                        onValueChange={(id) => addPackToTray(id, "collection")}
                      />
                      <SelectMenu
                        label="Add from Supply"
                        searchable
                        searchPlaceholder="Search Supply packs…"
                        placeholder="+ Supply"
                        value=""
                        options={packOptions}
                        disabled={remainingPacks <= 0 || packOptions.length === 0}
                        onValueChange={(id) => addPackToTray(id, "supply")}
                      />
                    </div>
                  ) : (
                    <SelectMenu
                      label="Add booster pack"
                      searchable
                      searchPlaceholder="Search booster packs…"
                      placeholder="+ Add booster pack"
                      value=""
                      options={packOptions}
                      disabled={remainingPacks <= 0 || packOptions.length === 0}
                      onValueChange={(id) => addPackToTray(id, "open")}
                    />
                  )}

                  {packTray.length === 0 && supplyLoading ? (
                    <p role="status">Loading Supply packs…</p>
                  ) : packTray.length === 0 && retrySupply ? (
                    <div className={s.packTrayEmptyBooster}>
                      <EmptyState
                        size="compact"
                        illustration="packs"
                        title="Couldn’t load Supply packs"
                        action={
                          <ActionButton treatment="compact-form" onClick={retrySupply}>
                            Retry
                          </ActionButton>
                        }
                      />
                    </div>
                  ) : packTray.length === 0 ? (
                    <div className={s.packTrayEmptyBooster}>
                      <EmptyState
                        size="compact"
                        illustration="packs"
                        title={
                          (mode === "collection"
                            ? packOptions.length === 0 &&
                              collectionPackOptions.length === 0
                            : packOptions.length === 0)
                            ? mode === "collection"
                              ? "No owned or Supply packs available"
                              : "No Supply packs available"
                            : `Add ${totalEventPacks} booster packs`
                        }
                      />
                    </div>
                  ) : (
                    <div className={s.packTrayGridBooster}>
                      {packTray.map((entry) => {
                        const pack = packById.get(entry.packId);
                        if (!pack) return null;
                        const productLine = classifyMtgjsonProductLine(
                          undefined,
                          undefined,
                          pack.title,
                        );
                        const modelKind = resolveSealedModelKind(productLine, pack.title);
                        const unit = pack.packEquivalent ?? 1;
                        return (
                          <div key={entry.id} className={s.packMiniCard}>
                            {mode === "collection" && (
                              <span
                                className={
                                  entry.source === "collection"
                                    ? s.packSourceCornerOwned
                                    : s.packSourceCornerSupply
                                }
                              >
                                {entry.source === "collection"
                                  ? "Collection"
                                  : "Supply"}
                              </span>
                            )}
                            <button
                              type="button"
                              className={s.packMiniRemove}
                              aria-label={`Remove ${pack.title}`}
                              onClick={() => removeTrayEntry(entry.id)}
                            >
                              <X size={12} aria-hidden="true" />
                            </button>
                            <button
                              type="button"
                              className={s.packStillButton}
                              aria-label={`Inspect ${pack.title}`}
                              onClick={(e) => {
                                zoom.openSealed(
                                  {
                                    setCode: pack.setCode,
                                    setName: pack.setName ?? pack.title,
                                    title: pack.title,
                                    productLine,
                                    modelKind,
                                  },
                                  e.currentTarget,
                                  { sourceKey: `tray:${entry.id}` },
                                );
                              }}
                            >
                              <SealedProductStill
                                className={s.packStillBox}
                                setCode={pack.setCode}
                                setName={pack.setName ?? pack.title}
                                title={pack.title}
                                productLine={productLine}
                                modelKind={modelKind}
                              />
                            </button>
                            <span className={s.packMiniName} title={pack.title}>
                              {pack.setName ?? pack.title}
                            </span>
                            <QuantityControl
                              label={pack.title}
                              value={entry.quantity}
                              size="xs"
                              removeOnDecrease={entry.quantity <= 1}
                              canDecrease={entry.quantity > 0}
                              canIncrease={remainingPacks >= unit}
                              onDecrease={() => stepTrayEntry(entry.id, -1)}
                              onIncrease={() => stepTrayEntry(entry.id, 1)}
                            />
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              )}

              {/* Imprinted Card Tray for Prize Pool (matches Booster Packs card grid) */}
              <div className={s.packTrayWell}>
                <div className={s.packTrayHeader}>
                  <span className={s.packTrayTitle}>Prize pool</span>
                  {prizeSlots.length > 1 && (
                    <button
                      type="button"
                      className={s.prizeSortBtn}
                      onClick={sortPrizesByRank}
                      title="Sort prizes by placement"
                    >
                      <ArrowUpDown size={11} aria-hidden="true" />
                      <span>Sort</span>
                    </button>
                  )}
                </div>

                {mode === "collection" ? (
                  <div className={s.modalFormGrid}>
                    <SelectMenu
                      label="Add prize from collection"
                      searchable
                      searchPlaceholder="Search cards & sealed…"
                      placeholder="+ Collection"
                      value=""
                      options={hostAssetOptions}
                      disabled={prizeSlots.length >= 6}
                      onValueChange={(id) => addPrizeItem("host_asset", id)}
                    />
                    <SelectMenu
                      label="Add prize from Supply"
                      searchable
                      searchPlaceholder="Search Supply…"
                      placeholder="+ Supply"
                      value=""
                      options={prizeSupplyOptions}
                      disabled={
                        prizeSlots.length >= 6 || prizeSupplyOptions.length === 0
                      }
                      onValueChange={(id) => addPrizeItem("supply_purchase", id)}
                    />
                  </div>
                ) : (
                  <SelectMenu
                    label="Add prize from collection"
                    searchable
                    searchPlaceholder="Search cards & sealed…"
                    placeholder="+ Collection"
                    value=""
                    options={hostAssetOptions}
                    disabled={prizeSlots.length >= 6}
                    onValueChange={(id) => addPrizeItem("host_asset", id)}
                  />
                )}

                {prizeSlots.length === 0 ? (
                  <div className={s.packTrayEmptyPrize}>
                    <EmptyState
                      size="compact"
                      illustration="prizes"
                      title={
                        mode === "collection" || hostAssetOptions.length > 0
                          ? "No prizes added yet"
                          : "No collection items available"
                      }
                    />
                  </div>
                ) : (
                  <div className={s.packTrayGridPrize}>
                    {prizeSlots.map((slot) => {
                      const isSupply = slot.sourceKind === "supply_purchase";
                      const pack = isSupply ? packById.get(slot.itemId) : undefined;
                      const asset = !isSupply
                        ? hostAssetById.get(slot.itemId)
                        : undefined;
                      const itemName = isSupply
                        ? (pack?.title ?? "")
                        : (asset?.label ?? "");
                      const setCode = isSupply ? pack?.setCode : asset?.setCode;
                      const isCard = !isSupply && asset?.assetKind === "card";
                      const rankLabel = ordinalRank(slot.targetRank);
                      const rankClass =
                        slot.targetRank === 1
                          ? s.prizeRankGold
                          : slot.targetRank === 2
                            ? s.prizeRankSilver
                            : slot.targetRank === 3
                              ? s.prizeRankBronze
                              : s.prizeRankNeutral;
                      const usedElsewhere = isSupply
                        ? 0
                        : prizeSlots
                            .filter(
                              (other) =>
                                other.id !== slot.id &&
                                other.sourceKind === "host_asset" &&
                                other.itemId === slot.itemId,
                            )
                            .reduce((sum, other) => sum + other.quantity, 0);
                      const maxQty = isSupply
                        ? 12
                        : Math.max(0, (asset?.availableQuantity ?? 1) - usedElsewhere);
                      return (
                        <div key={slot.id} className={s.packMiniCard}>
                          <span
                            className={
                              isSupply
                                ? s.packSourceCornerSupply
                                : s.packSourceCornerOwned
                            }
                          >
                            {isSupply ? "Supply" : "Collection"}
                          </span>
                          <button
                            type="button"
                            className={s.packMiniRemove}
                            aria-label={`Remove ${itemName}`}
                            onClick={() => removePrizeSlot(slot.id)}
                          >
                            <X size={12} aria-hidden="true" />
                          </button>

                          {isCard && asset?.faceUrl ? (
                            <button
                              type="button"
                              className={s.packStillButton}
                              aria-label={`Inspect ${itemName}`}
                              onClick={(e) => {
                                zoom.openCard(
                                  toEventCardZoomCard({
                                    name: itemName,
                                    faceUrl: asset.faceUrl ?? null,
                                    backUrl: asset.backUrl ?? null,
                                    finish: asset.finish ?? null,
                                    setCode: asset.setCode ?? null,
                                    collectorNumber: asset.collectorNumber ?? null,
                                    layout: asset.layout ?? null,
                                    typeLine: asset.typeLine ?? null,
                                    promoTypes: asset.promoTypes ?? null,
                                    frameEffects: asset.frameEffects ?? null,
                                    borderColor: asset.borderColor ?? null,
                                    fullArt: asset.fullArt ?? null,
                                    squareCorners: Boolean(asset.squareCorners),
                                  }),
                                  e.currentTarget,
                                  { sourceKey: `prize-card:${slot.id}` },
                                );
                              }}
                            >
                              <img
                                src={asset.faceUrl}
                                alt={itemName}
                                className={s.prizeCardArtImg}
                                draggable={false}
                              />
                            </button>
                          ) : isCard ? (
                            <div className={s.packStillFrame}>
                              {setCode ? (
                                <SetBadge
                                  setCode={setCode}
                                  setName={itemName}
                                  size="md"
                                />
                              ) : (
                                <span className={s.packTrayMuted}>CARD</span>
                              )}
                            </div>
                          ) : setCode ? (
                            (() => {
                              const pLine = classifyMtgjsonProductLine(
                                undefined,
                                undefined,
                                itemName,
                              );
                              const mKind = resolveSealedModelKind(pLine, itemName);
                              return (
                                <button
                                  type="button"
                                  className={s.packStillButton}
                                  aria-label={`Inspect ${itemName}`}
                                  onClick={(e) => {
                                    zoom.openSealed(
                                      {
                                        setCode,
                                        setName: pack?.setName ?? itemName,
                                        title: itemName,
                                        productLine: pLine,
                                        modelKind: mKind,
                                      },
                                      e.currentTarget,
                                      { sourceKey: `prize-sealed:${slot.id}` },
                                    );
                                  }}
                                >
                                  <SealedProductStill
                                    className={s.packStillBox}
                                    setCode={setCode}
                                    setName={pack?.setName ?? itemName}
                                    title={itemName}
                                    productLine={pLine}
                                    modelKind={mKind}
                                  />
                                </button>
                              );
                            })()
                          ) : null}

                          <span className={s.packMiniName} title={itemName}>
                            {isSupply ? (pack?.setName ?? itemName) : itemName}
                          </span>

                          <button
                            type="button"
                            className={rankClass}
                            title="Click to change placement"
                            aria-label={`Change placement (currently ${rankLabel})`}
                            onClick={() => cyclePrizeRank(slot.id)}
                          >
                            {rankLabel}
                          </button>

                          <QuantityControl
                            label={itemName}
                            value={slot.quantity}
                            size="xs"
                            removeOnDecrease={slot.quantity <= 1}
                            canDecrease={slot.quantity > 0}
                            canIncrease={slot.quantity < maxQty}
                            onDecrease={() => stepPrizeQty(slot.id, -1)}
                            onIncrease={() => stepPrizeQty(slot.id, 1)}
                          />
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>

              {mode === "collection" && (
                <div className={s.modalField}>
                  <span className={s.modalFieldLabel}>
                    {topMode === "limited" ? "Additional entry fee" : "Entry fee"}
                  </span>
                  {tradeRestricted ? (
                    <div
                      className={s.lockedEntryField}
                      aria-disabled="true"
                      title="Entry fees unlock once your account is no longer trade-restricted."
                    >
                      <span className={s.lockedEntryLeft}>
                        <Lock size={13} aria-hidden="true" />
                        <span>Locked for new accounts</span>
                      </span>
                      <span className={s.lockedEntryBadge}>0 / player</span>
                    </div>
                  ) : (
                    <TextField
                      label={
                        topMode === "limited" ? "Additional entry fee" : "Entry fee"
                      }
                      hideLabel
                      treatment="compact-form"
                      type="number"
                      min={0}
                      max={100000}
                      value={prizeFee}
                      onValueChange={setPrizeFee}
                      leading={
                        topMode === "limited" ? (
                          <span className={s.entryFeePlus} aria-hidden="true">
                            +
                          </span>
                        ) : undefined
                      }
                      trailing={
                        <span className={s.entryFeeTrailing}>
                          <img
                            src={COIN_ICON_SRC}
                            alt="Spellwake coins"
                            className={s.coinFieldIcon}
                          />
                          <span>/ player</span>
                        </span>
                      }
                    />
                  )}
                </div>
              )}

              {mode === "collection" && (
                <div className={s.packCostSummary}>
                  <span>Entry fee (per player)</span>
                  <span className={s.entryFeeValueGroup}>
                    <CoinAmount
                      amount={totalEntryPerPlayer}
                      iconSrc={COIN_ICON_SRC}
                      className={s.entryEstimateCoin}
                    />
                    {topMode === "limited" &&
                      limitedType !== "cube_draft" &&
                      supplyEntryBreakdown.subsidizablePacks.length > 0 && (
                        <span className={s.entryBreakdownInline}>
                          <span>(</span>
                          {supplyEntryBreakdown.subsidizablePacks.map((p, idx) => (
                            <span
                              key={p.setCode}
                              className={s.entryBreakdownPart}
                            >
                              {idx > 0 && <span className={s.entryBreakdownOp}>+</span>}
                              <span>{p.count}</span>
                              <X size={9} aria-hidden="true" />
                              <span className={s.entryBreakdownSetWrap}>
                                <SetBadge
                                  setCode={p.setCode}
                                  setName={p.setName}
                                  size="md"
                                />
                              </span>
                            </span>
                          ))}
                          {nonPackCoinsPerPlayer > 0 && (
                            <span className={s.entryBreakdownPart}>
                              <span className={s.entryBreakdownOp}>+</span>
                              <img
                                src={COIN_ICON_SRC}
                                alt="Spellwake coins"
                                className={s.entryBreakdownCoinIcon}
                              />
                              <span>{nonPackCoinsPerPlayer.toLocaleString()}</span>
                            </span>
                          )}
                          <span>)</span>
                        </span>
                      )}
                  </span>
                </div>
              )}
                    </div>
                  </motion.div>
                )}
              </AnimatePresence>
            </section>

            {/* Very bottom: Host keeps cards (when host funds all packs) & Host as spectator */}
            <div className={s.bottomMiscGroup}>
              {canHostKeepAllCards && (
                <div className={s.bottomMiscRow}>
                  <span className={s.switchLabel}>Host keeps cards</span>
                  <SettingSwitch
                    label="Host keeps cards"
                    checked={hostKeepsAll}
                    onCheckedChange={setHostKeepsAll}
                  />
                </div>
              )}
              <div className={s.bottomMiscRow}>
                <span className={s.switchLabel}>Host as spectator</span>
                <SettingSwitch
                  label="Host as spectator"
                  checked={hostIsSpectator}
                  onCheckedChange={setHostIsSpectator}
                />
              </div>
            </div>
          </div>
          <div className={d.foot}>
            <div className={d.actions}>
              <ActionButton
                treatment="form"
                disabled={submitting}
                onClick={onClose}
              >
                Cancel
              </ActionButton>
              <ActionButton
                emphasis="primary"
                treatment="form"
                className={d.primaryAction}
                pending={submitting}
                disabled={!selectedProfile || missingCube || missingPack}
                onClick={handleSubmit}
              >
                <span>Create table</span>
                <ArrowRight size={15} aria-hidden="true" />
              </ActionButton>
            </div>
          </div>
        </div>
      </div>
      <EventMediaZoomOverlay zoom={zoom} />
    </Dialog>
  );
}
