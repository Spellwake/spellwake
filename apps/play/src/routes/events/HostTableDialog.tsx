import { useEffect, useMemo, useState, type ReactElement } from "react";
import { ArrowRight, Plus, X } from "@spellwake/ui/icons";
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
  Dialog,
  SelectMenu,
  SettingSwitch,
  TabBar,
  TextField,
  type SelectOption,
} from "@spellwake/ui";
import { SetBadge } from "../../components/SetBadge";
import { isCommanderFormatLabel } from "../../data/commander-brackets";
import { tableProfileLabel } from "./tables-types";
import * as s from "./table-lobby.css";

export interface TableProfileOption {
  id: string;
  key: string;
  minSeats: number;
  maxSeats: number;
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
}

export interface LimitedCubeOption {
  id: string;
  revisionId: string;
  name: string;
  cardCount: number;
  isCommanderCube: boolean;
}

export interface HostPrizeAssetOption {
  assetDefinitionId: string;
  label: string;
  availableQuantity: number;
  setCode?: string | null;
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
  commanderBracket?: number;
  cubeRevisionId?: string;
  limitedOwnership?: EventLimitedOwnership;
  packFundingMode?: EventPackFundingMode;
  requiredSealedProductId?: string;
  requiredProductQty?: number;
  hostOwnedPacksToUse?: number;
  poolId?: string;
  entryProductUnitCoins?: number;
  packMix?: Array<{ sealedProductId: string; setCode: string; title: string }>;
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

const COIN_ICON_SRC = `${import.meta.env.BASE_URL}coin.svg`;

const VISIBILITY_OPTIONS: readonly SelectOption[] = [
  { value: "friends_only", label: "Friends" },
  { value: "open", label: "Open" },
  { value: "invite_only", label: "Private" },
];

const LIMITED_EVENT_OPTIONS: readonly SelectOption[] = [
  { value: "booster_draft", label: "Booster Draft" },
  { value: "sealed_deck", label: "Sealed Deck" },
  { value: "cube_draft", label: "Cube Draft" },
];

const STRUCTURE_OPTIONS: readonly SelectOption[] = [
  { value: "single_game", label: "Single Game" },
  { value: "swiss", label: "Swiss" },
  { value: "single_elimination", label: "Single Elimination" },
  { value: "round_robin", label: "Round Robin" },
];

const STRUCTURE_CAPTIONS: Record<StructureChoice, string> = {
  single_game: "One match, then done.",
  swiss: "Everyone plays all rounds, paired by record.",
  single_elimination: "Win to advance; one loss eliminates.",
  round_robin: "Everyone plays every other player once.",
};

function profileSupportsTournament(profileKey: string | undefined): boolean {
  return profileKey === "duel_1v1" || profileKey === "two_headed_giant";
}

function profileSupportsRoi(profileKey: string | undefined): boolean {
  return (
    profileKey === "commander_ffa" ||
    profileKey === "free_for_all" ||
    profileKey === "emperor" ||
    profileKey === "kingdoms"
  );
}

function isMultiplayerConstructedFormat(name: string | undefined): boolean {
  if (!name) return false;
  if (/\bduel\b/i.test(name)) return false;
  return /\b(commander|oathbreaker|predh)\b/i.test(name);
}

function isCommanderBracketFormat(name: string | undefined): boolean {
  return name ? isCommanderFormatLabel(name) : false;
}

function computedTotalRounds(
  structure: StructureChoice,
  targetSeats: number,
  profileKey: string | undefined,
  swissRounds: number,
): number {
  if (structure === "single_game") return 1;
  if (structure === "swiss") return swissRounds;
  const sides = profileKey === "two_headed_giant" ? Math.max(2, Math.floor(targetSeats / 2)) : targetSeats;
  if (structure === "single_elimination") {
    return Math.max(1, Math.round(Math.log2(Math.max(2, sides))));
  }
  // Round robin: every side plays every other side once.
  return Math.max(1, sides - 1);
}

const ROUND_OPTIONS: readonly SelectOption[] = [
  { value: "2", label: "2" },
  { value: "3", label: "3" },
  { value: "4", label: "4" },
  { value: "5", label: "5" },
];

const BRACKET_OPTIONS: readonly SelectOption[] = [
  { value: "none", label: "Any bracket" },
  { value: "1", label: "Bracket 1 · Exhibition" },
  { value: "2", label: "Bracket 2 · Core" },
  { value: "3", label: "Bracket 3 · Upgraded" },
  { value: "4", label: "Bracket 4 · Optimized" },
  { value: "5", label: "Bracket 5 · cEDH" },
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

const PRIZE_RANK_OPTIONS: readonly SelectOption[] = [
  { value: "1", label: "1st" },
  { value: "2", label: "2nd" },
  { value: "3", label: "3rd" },
];

const PRIZE_QTY_OPTIONS: readonly SelectOption[] = [
  { value: "1", label: "1×" },
  { value: "2", label: "2×" },
  { value: "3", label: "3×" },
  { value: "4", label: "4×" },
  { value: "6", label: "6×" },
];

interface DraftPrizeSlot {
  id: string;
  targetRank: string;
  sourceKind: "supply_purchase" | "host_asset";
  itemId: string;
  quantity: string;
}

const FUNDING_OPTIONS: readonly SelectOption[] = [
  { value: "player_funded", label: "Each player" },
  { value: "host_funded", label: "Host provides all" },
];

const OWNERSHIP_OPTIONS: readonly SelectOption[] = [
  { value: "keeper", label: "Keep cards" },
  { value: "host_keeps_all", label: "Host keeps all" },
];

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
        { value: "8", label: "8 seats (4 teams)" },
        { value: "12", label: "12 seats (6 teams)" },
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
        { value: "8", label: "8 seats (4 teams)" },
        { value: "16", label: "16 seats (8 teams)" },
        { value: "32", label: "32 seats (16 teams)" },
      ];
    }
    return [
      { value: "8", label: "8 seats" },
      { value: "4", label: "4 seats" },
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
      return [{ value: "4", label: "4 seats (2v2)" }];
    case "duel_1v1":
      return [{ value: "2", label: "2 seats" }];
    case "commander_ffa":
      return [{ value: "4", label: "4 seats" }];
    case "free_for_all":
      return [
        { value: "4", label: "4 seats" },
        { value: "3", label: "3 seats" },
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

/**
 * Quiet obsidian Host Table creation modal.
 * Separates table configuration from the live lobby so rules stay locked once seated.
 */
export function HostTableDialog({
  open,
  mode,
  profiles,
  formats,
  packs,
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
  packs: readonly LimitedPackOption[];
  cubes: readonly LimitedCubeOption[];
  hostPrizeAssets?: readonly HostPrizeAssetOption[];
  tradeRestricted?: boolean;
  submitting: boolean;
  onClose: () => void;
  onCreate: (payload: HostTablePayload) => void;
}): ReactElement {
  const selectableProfiles = useMemo(
    () => profiles.filter((p) => p.key !== "commander_ffa"),
    [profiles],
  );
  const defaultProfile =
    selectableProfiles.find((p) => p.key === "free_for_all") ??
    selectableProfiles[0] ??
    profiles[0];
  const defaultFormat =
    formats.find((f) => /\bcommander\b/i.test(f.name)) ?? formats[0];
  const defaultPack = packs[0];
  const defaultCube = cubes[0];

  const [topMode, setTopMode] = useState<TopPlayMode>("constructed");
  const [limitedType, setLimitedType] =
    useState<LimitedEventType>("booster_draft");
  const [title, setTitle] = useState("");
  const [hasCustomTitle, setHasCustomTitle] = useState(false);
  const [visibility, setVisibility] = useState<EventVisibility>("friends_only");
  const [formatId, setFormatId] = useState(defaultFormat?.id ?? "");
  const [profileId, setProfileId] = useState(defaultProfile?.id ?? "");
  const [hasCustomProfile, setHasCustomProfile] = useState(false);
  const [structure, setStructure] = useState<StructureChoice>("single_game");
  const [seatsValue, setSeatsValue] = useState(
    defaultProfile?.key === "free_for_all"
      ? "4"
      : String(defaultProfile?.minSeats ?? 4),
  );
  const [rounds, setRounds] = useState("3");
  const [selectedPackId, setSelectedPackId] = useState(defaultPack?.id ?? "");
  const [mixPacks, setMixPacks] = useState(false);
  const [slotPackIds, setSlotPackIds] = useState<string[]>([]);
  const [useOwnedPacksFirst, setUseOwnedPacksFirst] = useState(true);
  const [selectedCubeRevId, setSelectedCubeRevId] = useState(
    defaultCube?.revisionId ?? "",
  );
  const [packFundingMode, setPackFundingMode] =
    useState<EventPackFundingMode>(
      mode === "collection" ? "player_funded" : "none",
    );
  const [limitedOwnership, setLimitedOwnership] =
    useState<EventLimitedOwnership>(
      mode === "collection" ? "keeper" : "open_free",
    );
  const [prizeFee, setPrizeFee] = useState("0");
  const [prizeSlots, setPrizeSlots] = useState<DraftPrizeSlot[]>([]);
  const [commanderBracket, setCommanderBracket] = useState("none");
  const [planechaseEnabled, setPlanechaseEnabled] = useState(false);
  const [rangeOfInfluence, setRangeOfInfluence] = useState("none");
  const [hostIsSpectator, setHostIsSpectator] = useState(false);

  useEffect(() => {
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
    if (!selectedPackId && defaultPack) {
      setSelectedPackId(defaultPack.id);
    }
    if (!selectedCubeRevId && defaultCube) {
      setSelectedCubeRevId(defaultCube.revisionId);
    }
  }, [
    defaultCube,
    defaultFormat,
    defaultPack,
    defaultProfile,
    formatId,
    profileId,
    selectedCubeRevId,
    selectedPackId,
  ]);

  const selectedProfile =
    selectableProfiles.find((p) => p.id === profileId) ?? defaultProfile;
  const selectedFormat = formats.find((f) => f.id === formatId) ?? defaultFormat;
  const selectedPack = packs.find((p) => p.id === selectedPackId) ?? defaultPack;
  const selectedCube =
    cubes.find((c) => c.revisionId === selectedCubeRevId) ?? defaultCube;
  const supportsTournament = profileSupportsTournament(selectedProfile?.key);
  const effectiveStructure: StructureChoice = supportsTournament
    ? structure
    : "single_game";
  const isSwiss = effectiveStructure === "swiss";
  const isMultiplayerFormat =
    topMode === "constructed" &&
    isMultiplayerConstructedFormat(selectedFormat?.name);
  const isCommander =
    topMode === "constructed" &&
    isCommanderBracketFormat(selectedFormat?.name);
  const canMixPacks = mode === "open";
  const activeMixPacks = canMixPacks && mixPacks;
  const supportsRoi =
    profileSupportsRoi(selectedProfile?.key) && Number(seatsValue) >= 4;

  // Reset to Single Game whenever the selected profile does not support two-sided tournaments.
  useEffect(() => {
    if (!supportsTournament && structure !== "single_game") {
      setStructure("single_game");
    }
  }, [structure, supportsTournament]);

  // Clear Mix packs in Collection mode (multi-SKU Collection escrow is not yet supported).
  useEffect(() => {
    if (!canMixPacks && mixPacks) {
      setMixPacks(false);
    }
  }, [canMixPacks, mixPacks]);

  // Reset Range of influence whenever the selected profile/seats do not support it.
  useEffect(() => {
    if (!supportsRoi && rangeOfInfluence !== "none") {
      setRangeOfInfluence("none");
    }
  }, [rangeOfInfluence, supportsRoi]);

  const packSlotCount = limitedType === "sealed_deck" ? 6 : 3;
  const resolvedSlotPacks = useMemo(() => {
    const fallback = selectedPack ?? defaultPack;
    return Array.from({ length: packSlotCount }, (_, idx) => {
      const slotId = activeMixPacks ? slotPackIds[idx] : selectedPack?.id;
      return packs.find((p) => p.id === slotId) ?? fallback;
    }).filter((p): p is LimitedPackOption => Boolean(p));
  }, [activeMixPacks, defaultPack, packSlotCount, packs, selectedPack, slotPackIds]);

  // Keep slot array synced when toggling Mix packs on or changing pack count.
  useEffect(() => {
    if (!activeMixPacks) return;
    setSlotPackIds((prev) => {
      const fillId = selectedPack?.id ?? defaultPack?.id ?? "";
      if (prev.length === packSlotCount && prev.every(Boolean)) return prev;
      return Array.from({ length: packSlotCount }, (_, idx) => prev[idx] || fillId);
    });
  }, [activeMixPacks, defaultPack?.id, packSlotCount, selectedPack?.id]);

  // Keep default table profile aligned with format/cube (Commander/Oathbreaker/PreDH/Commander Cube -> Free-for-All,
  // 1v1 formats & standard Limited -> 1v1 Duel) unless the host explicitly picked a custom table profile.
  useEffect(() => {
    if (hasCustomProfile || selectableProfiles.length === 0) return;
    const prefersFfa =
      (topMode === "constructed" && isMultiplayerFormat) ||
      (topMode === "limited" &&
        limitedType === "cube_draft" &&
        Boolean(selectedCube?.isCommanderCube));
    const preferredKey = prefersFfa ? "free_for_all" : "duel_1v1";
    const match =
      selectableProfiles.find((p) => p.key === preferredKey) ?? defaultProfile;
    if (match && match.id !== profileId) {
      setProfileId(match.id);
    }
  }, [
    defaultProfile,
    hasCustomProfile,
    isMultiplayerFormat,
    limitedType,
    profileId,
    selectableProfiles,
    selectedCube?.isCommanderCube,
    topMode,
  ]);

  // Default Booster Draft and non-Commander Cube Draft to Swiss (8 seats); Sealed and Constructed to Single Game.
  useEffect(() => {
    if (topMode === "limited") {
      const isStandardDraft =
        limitedType === "booster_draft" ||
        (limitedType === "cube_draft" && !selectedCube?.isCommanderCube);
      setStructure(isStandardDraft ? "swiss" : "single_game");
    } else {
      setStructure("single_game");
    }
  }, [limitedType, selectedCube?.isCommanderCube, topMode]);

  // Own packs always means players keep their cards; Host keeps all is only valid when host funds packs.
  useEffect(() => {
    if (packFundingMode === "player_funded" && limitedOwnership !== "keeper") {
      setLimitedOwnership("keeper");
    }
  }, [limitedOwnership, packFundingMode]);

  const seatOptions = useMemo(
    () => seatOptionsFor(selectedProfile?.key, effectiveStructure),
    [selectedProfile?.key, effectiveStructure],
  );
  const profileOptions = useMemo<SelectOption[]>(
    () =>
      selectableProfiles.map((p) => ({
        value: p.id,
        label: profileLabel(p.key),
      })),
    [selectableProfiles],
  );
  const formatOptions = useMemo<SelectOption[]>(
    () => formats.map((f) => ({ value: f.id, label: f.name })),
    [formats],
  );
  const packOptions = useMemo<SelectOption[]>(
    () =>
      packs.map((p) => ({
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
                    <span className={s.packOwnedTag}>Own {p.ownedQuantity}</span>
                  )}
                  {p.unitCoins > 0 && (
                    <>
                      <span>{p.unitCoins.toLocaleString()}</span>
                      <img
                        src={COIN_ICON_SRC}
                        alt=""
                        aria-hidden="true"
                        className={s.packOptionCoin}
                      />
                    </>
                  )}
                </span>
              ),
            }
          : {}),
      })),
    [mode, packs],
  );
  const cubeOptions = useMemo<SelectOption[]>(
    () =>
      cubes.map((c) => ({
        value: c.revisionId,
        label: `${c.name} · ${c.cardCount} cards`,
      })),
    [cubes],
  );

  const hostAssetOptions = useMemo<SelectOption[]>(
    () =>
      hostPrizeAssets.map((a) => ({
        value: a.assetDefinitionId,
        label: a.label,
        ...(a.setCode
          ? { leading: <SetBadge setCode={a.setCode} setName={a.label} size="sm" /> }
          : {}),
        trailing: <span className={s.packOwnedTag}>Own {a.availableQuantity}</span>,
      })),
    [hostPrizeAssets],
  );

  const prizeSourceOptions = useMemo<SelectOption[]>(() => {
    const opts: SelectOption[] = [];
    if (mode === "collection" && packs.length > 0) {
      opts.push({ value: "supply_purchase", label: "From Supply" });
    }
    if (hostPrizeAssets.length > 0) {
      opts.push({ value: "host_asset", label: "From my collection" });
    }
    return opts;
  }, [hostPrizeAssets.length, mode, packs.length]);

  const resolvedPrizePayload = useMemo<HostPrizeSlotPayload[]>(() => {
    const out: HostPrizeSlotPayload[] = [];
    for (const slot of prizeSlots) {
      const qty = Math.max(1, Math.floor(Number(slot.quantity) || 1));
      const rank = Math.max(1, Math.floor(Number(slot.targetRank) || 1));
      if (slot.sourceKind === "supply_purchase" && mode === "collection") {
        const pack = packs.find((p) => p.id === slot.itemId) ?? defaultPack;
        if (!pack) continue;
        out.push({
          targetRank: rank,
          sourceKind: "supply_purchase",
          poolId: pack.poolId,
          sealedProductId: pack.id,
          quantity: qty,
        });
      } else if (slot.sourceKind === "host_asset") {
        const asset =
          hostPrizeAssets.find((a) => a.assetDefinitionId === slot.itemId) ??
          hostPrizeAssets[0];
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
  }, [defaultPack, hostPrizeAssets, mode, packs, prizeSlots]);

  const supplyPrizeCost = useMemo(() => {
    let total = 0;
    for (const slot of resolvedPrizePayload) {
      if (slot.sourceKind === "supply_purchase" && slot.sealedProductId) {
        const pack = packs.find((p) => p.id === slot.sealedProductId);
        total += (pack?.unitCoins ?? 0) * slot.quantity;
      }
    }
    return total;
  }, [packs, resolvedPrizePayload]);

  function handleAddPrizeSlot() {
    const defaultSource: "supply_purchase" | "host_asset" =
      mode === "collection" && packs.length > 0
        ? "supply_purchase"
        : "host_asset";
    const defaultItemId =
      defaultSource === "supply_purchase"
        ? (defaultPack?.id ?? "")
        : (hostPrizeAssets[0]?.assetDefinitionId ?? "");
    const nextRank = String(Math.min(3, prizeSlots.length + 1));
    setPrizeSlots((prev) => [
      ...prev,
      {
        id: `prize-${Date.now()}-${prev.length}`,
        targetRank: nextRank,
        sourceKind: defaultSource,
        itemId: defaultItemId,
        quantity: "1",
      },
    ]);
  }

  const suggestedTitle = useMemo(() => {
    const base =
      topMode === "constructed"
        ? (selectedFormat?.name ?? "Constructed")
        : limitedType === "booster_draft"
          ? "Booster Draft"
          : limitedType === "sealed_deck"
            ? "Sealed"
            : "Cube Draft";
    const parts: string[] = [];
    if (topMode === "limited" && limitedType !== "cube_draft") {
      if (activeMixPacks && resolvedSlotPacks.length > 0) {
        const distinctCodes = Array.from(
          new Set(resolvedSlotPacks.map((p) => p.setCode)),
        );
        parts.push(
          distinctCodes.length > 1
            ? `Chaos (${distinctCodes.slice(0, 3).join("/")})`
            : distinctCodes[0] ?? "",
        );
      } else if (selectedPack) {
        parts.push(selectedPack.setCode);
      }
    }
    if (topMode === "limited" && limitedType === "cube_draft" && selectedCube) {
      parts.push(selectedCube.name);
    }
    parts.push(base);
    if (isCommander && commanderBracket !== "none") {
      parts.push(`Bracket ${commanderBracket}`);
    }
    return parts.filter(Boolean).join(" · ").slice(0, 64);
  }, [
    commanderBracket,
    isCommander,
    limitedType,
    mixPacks,
    resolvedSlotPacks,
    selectedCube,
    selectedFormat?.name,
    selectedPack,
    topMode,
  ]);

  useEffect(() => {
    if (!hasCustomTitle) setTitle(suggestedTitle);
  }, [hasCustomTitle, suggestedTitle]);

  useEffect(() => {
    if (!seatOptions.some((o) => o.value === seatsValue) && seatOptions[0]) {
      setSeatsValue(seatOptions[0].value);
    }
  }, [seatOptions, seatsValue]);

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
      Number(rounds) || 3,
    );
    const resolvedOwnership: EventLimitedOwnership =
      mode === "collection"
        ? packFundingMode === "host_funded"
          ? limitedOwnership
          : "keeper"
        : "open_free";

    const isPackLimited = topMode === "limited" && limitedType !== "cube_draft";
    const isCubeLimited = topMode === "limited" && limitedType === "cube_draft";
    const resolvedQty = limitedType === "sealed_deck" ? 6 : 3;
    const primaryPack = resolvedSlotPacks[0] ?? selectedPack;
    const hostOwnedToUse =
      mode === "collection" && useOwnedPacksFirst && primaryPack
        ? Math.max(0, primaryPack.ownedQuantity)
        : 0;
    const mixLabel = activeMixPacks
      ? resolvedSlotPacks.map((p) => p.setCode).join(" / ")
      : primaryPack?.title;

    onCreate({
      playMode: mode,
      title: title.trim() || suggestedTitle || "New Table",
      cardSource: topMode === "constructed" ? "constructed" : limitedType,
      tournamentStructure: resolvedStructure,
      tableProfileRevisionId: resolvedProfileId,
      ...(topMode === "constructed" && selectedFormat
        ? { formatId: selectedFormat.id }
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
            packFundingMode: mode === "collection" ? packFundingMode : "none",
            ...(primaryPack
              ? {
                  requiredSealedProductId: primaryPack.id,
                  requiredProductQty: resolvedQty,
                  hostOwnedPacksToUse: hostOwnedToUse,
                  poolId: primaryPack.poolId,
                  entryProductUnitCoins:
                    mode === "collection" ? primaryPack.unitCoins : 0,
                  ...(activeMixPacks && resolvedSlotPacks.length > 0
                    ? {
                        packMix: resolvedSlotPacks.map((p) => ({
                          sealedProductId: p.id,
                          setCode: p.setCode,
                          title: p.title,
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

  const primaryPack = resolvedSlotPacks[0] ?? selectedPack;
  const seatedCount = Math.max(2, Number(seatsValue) || 4);
  const hostRequiredPacks =
    packFundingMode === "host_funded"
      ? packSlotCount * seatedCount
      : hostIsSpectator
        ? 0
        : packSlotCount;
  const hostOwnedAvailable = primaryPack?.ownedQuantity ?? 0;
  const hostOwnedUsed = useOwnedPacksFirst
    ? Math.min(hostRequiredPacks, hostOwnedAvailable)
    : 0;
  const hostSupplyNeeded = Math.max(0, hostRequiredPacks - hostOwnedUsed);
  const hostSupplyCost = hostSupplyNeeded * (primaryPack?.unitCoins ?? 0);

  const missingCube =
    topMode === "limited" && limitedType === "cube_draft" && !selectedCube;
  const missingPack =
    topMode === "limited" &&
    limitedType !== "cube_draft" &&
    mode === "collection" &&
    !selectedPack;

  const hasVariableSeats = seatOptions.length > 1;
  const fixedSeatsLabel =
    seatOptions[0]?.label ?? `${selectedProfile?.minSeats ?? 4} seats`;
  const computedRounds = computedTotalRounds(
    effectiveStructure,
    seatedCount,
    selectedProfile?.key,
    Number(rounds) || 3,
  );

  const readOnlySummaryTiles: Array<{ label: string; value: string }> = [];
  if (!supportsTournament) {
    readOnlySummaryTiles.push({
      label: "Structure",
      value: "Single Game",
    });
  }
  if (!hasVariableSeats) {
    readOnlySummaryTiles.push({
      label: "Seats",
      value: fixedSeatsLabel,
    });
  }
  if (
    effectiveStructure === "single_elimination" ||
    effectiveStructure === "round_robin"
  ) {
    readOnlySummaryTiles.push({
      label: "Rounds",
      value: `${computedRounds} rounds`,
    });
  }
  if (topMode === "limited" && limitedType !== "cube_draft") {
    readOnlySummaryTiles.push({
      label: "Packs",
      value: `${packSlotCount} per player`,
    });
  }
  const readOnlyFlowNote = supportsTournament
    ? STRUCTURE_CAPTIONS[effectiveStructure]
    : "One match, then done.";

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Host Table"
      className={s.hostModalDialog}
    >
      <div className={s.hostModalBody}>
        {/* Very top: Table name & Visibility on the same line */}
        <div className={s.nameVisibilityRow}>
          <div className={s.modalField}>
            <span className={s.modalFieldLabel}>Table name</span>
            <TextField
              label="Table name"
              hideLabel
              treatment="compact-form"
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

        {/* Mode tabs directly underneath */}
        <TabBar
          label="Table mode"
          value={topMode}
          onValueChange={setTopMode}
          tabs={[
            { value: "constructed", label: "Constructed" },
            { value: "limited", label: "Limited" },
          ]}
        />

        {/* Container 1: Game rules (selectors above slit, read-only facts below slit) */}
        <section className={s.sectionCard} aria-label="Game rules">
          <div className={s.sectionHeader}>
            <span className={s.sectionTitle}>Game rules</span>
          </div>

          <div className={s.modalFormGrid}>
            {topMode === "constructed" ? (
              <div className={s.modalField}>
                <span className={s.modalFieldLabel}>Format</span>
                <SelectMenu
                  label="Format"
                  searchable
                  searchPlaceholder="Search formats…"
                  value={selectedFormat?.id ?? ""}
                  options={formatOptions}
                  onValueChange={setFormatId}
                />
              </div>
            ) : (
              <div className={s.modalField}>
                <span className={s.modalFieldLabel}>Limited event</span>
                <SelectMenu
                  label="Limited event"
                  searchable
                  searchPlaceholder="Search events…"
                  value={limitedType}
                  options={LIMITED_EVENT_OPTIONS}
                  onValueChange={(v) => setLimitedType(v as LimitedEventType)}
                />
              </div>
            )}

            <div className={s.modalField}>
              <span className={s.modalFieldLabel}>Table profile</span>
              <SelectMenu
                label="Table profile"
                searchable
                searchPlaceholder="Search profiles…"
                value={selectedProfile?.id ?? ""}
                options={profileOptions}
                onValueChange={(next) => {
                  setProfileId(next);
                  setHasCustomProfile(true);
                }}
              />
            </div>
          </div>

          {/* Limited Packs or Cube picker */}
          {topMode === "limited" && limitedType !== "cube_draft" && (
            <div className={s.modalField}>
              <div className={s.packCardHeader}>
                <span className={s.modalFieldLabel}>Booster pack</span>
                {canMixPacks && (
                  <label className={s.packMixToggle}>
                    <span>Mix packs</span>
                    <SettingSwitch
                      label="Mix packs"
                      checked={mixPacks}
                      onCheckedChange={setMixPacks}
                    />
                  </label>
                )}
              </div>

              {!activeMixPacks ? (
                <SelectMenu
                  label="Booster pack"
                  searchable
                  searchPlaceholder="Search set or pack…"
                  value={selectedPack?.id ?? ""}
                  options={packOptions}
                  onValueChange={setSelectedPackId}
                  disabled={packOptions.length === 0}
                />
              ) : (
                <div className={s.packSlotsList}>
                  {Array.from({ length: packSlotCount }, (_, idx) => (
                    <div key={idx} className={s.packSlotRow}>
                      <span className={s.packSlotLabel}>Pack {idx + 1}</span>
                      <SelectMenu
                        label={`Pack ${idx + 1}`}
                        searchable
                        searchPlaceholder="Search set or pack…"
                        value={slotPackIds[idx] ?? selectedPack?.id ?? ""}
                        options={packOptions}
                        onValueChange={(next) =>
                          setSlotPackIds((prev) => {
                            const copy = Array.from(
                              { length: packSlotCount },
                              (_, i) => prev[i] ?? selectedPack?.id ?? "",
                            );
                            copy[idx] = next;
                            return copy;
                          })
                        }
                        disabled={packOptions.length === 0}
                      />
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {topMode === "limited" && limitedType === "cube_draft" && (
            <div className={s.modalField}>
              <span className={s.modalFieldLabel}>Cube</span>
              {cubeOptions.length > 0 ? (
                <SelectMenu
                  label="Cube"
                  searchable
                  searchPlaceholder="Search cubes…"
                  value={selectedCube?.revisionId ?? ""}
                  options={cubeOptions}
                  onValueChange={setSelectedCubeRevId}
                />
              ) : (
                <p className={s.modalHint}>
                  No sealed cubes in this mode yet (180+ cards required).
                </p>
              )}
            </div>
          )}

          {/* Event scale selectors (only shown when selectable) */}
          {supportsTournament ? (
            <div
              className={
                isSwiss
                  ? s.modalFormGrid3
                  : hasVariableSeats
                    ? s.modalFormGrid
                    : s.modalField
              }
            >
              <div className={s.modalField}>
                <span className={s.modalFieldLabel}>Structure</span>
                <SelectMenu
                  label="Structure"
                  searchable
                  searchPlaceholder="Search structure…"
                  value={effectiveStructure}
                  options={STRUCTURE_OPTIONS}
                  onValueChange={(v) => setStructure(v as StructureChoice)}
                />
              </div>

              {hasVariableSeats && (
                <div className={s.modalField}>
                  <span className={s.modalFieldLabel}>Seats</span>
                  <SelectMenu
                    label="Seats"
                    searchable
                    searchPlaceholder="Search seats…"
                    value={seatsValue}
                    options={seatOptions}
                    onValueChange={setSeatsValue}
                  />
                </div>
              )}

              {isSwiss && (
                <div className={s.modalField}>
                  <span className={s.modalFieldLabel}>Rounds</span>
                  <SelectMenu
                    label="Rounds"
                    value={rounds}
                    options={ROUND_OPTIONS}
                    onValueChange={setRounds}
                  />
                </div>
              )}
            </div>
          ) : hasVariableSeats ? (
            <div className={s.modalField}>
              <span className={s.modalFieldLabel}>Seats</span>
              <SelectMenu
                label="Seats"
                searchable
                searchPlaceholder="Search seats…"
                value={seatsValue}
                options={seatOptions}
                onValueChange={setSeatsValue}
              />
            </div>
          ) : null}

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

          {/* Second slit divider -> Read-only rules summary */}
          <hr className={s.rulesSlitDivider} />
          <div className={s.readOnlyFacts}>
            {readOnlySummaryTiles.length > 0 && (
              <div className={s.readOnlySpecGrid}>
                {readOnlySummaryTiles.map((item) => (
                  <div key={item.label} className={s.readOnlySpecTile}>
                    <span className={s.readOnlySpecLabel}>{item.label}</span>
                    <span className={s.readOnlySpecValue}>{item.value}</span>
                  </div>
                ))}
              </div>
            )}
            <p className={s.readOnlyNote}>{readOnlyFlowNote}</p>
          </div>
        </section>

        {/* Container 2: Stakes (Collection mode only) */}
        {mode === "collection" && (
          <section className={s.sectionCard} aria-label="Stakes">
            <div className={s.sectionHeader}>
              <span className={s.sectionTitle}>
                {topMode === "limited" && limitedType !== "cube_draft"
                  ? "Packs & stakes"
                  : "Stakes"}
              </span>
            </div>

            {topMode === "limited" && limitedType !== "cube_draft" && (
              <>
                <div
                  className={
                    packFundingMode === "host_funded"
                      ? s.modalFormGrid
                      : s.modalField
                  }
                >
                  <div className={s.modalField}>
                    <span className={s.modalFieldLabel}>Who provides packs</span>
                    <SelectMenu
                      label="Who provides packs"
                      value={packFundingMode}
                      options={FUNDING_OPTIONS}
                      onValueChange={(v) => {
                        const next = v as EventPackFundingMode;
                        setPackFundingMode(next);
                        if (next === "host_funded") {
                          setLimitedOwnership("host_keeps_all");
                        } else {
                          setLimitedOwnership("keeper");
                        }
                      }}
                    />
                  </div>
                  {packFundingMode === "host_funded" && (
                    <div className={s.modalField}>
                      <span className={s.modalFieldLabel}>Card ownership</span>
                      <SelectMenu
                        label="Card ownership"
                        value={limitedOwnership}
                        options={OWNERSHIP_OPTIONS}
                        onValueChange={(v) =>
                          setLimitedOwnership(v as EventLimitedOwnership)
                        }
                      />
                    </div>
                  )}
                </div>

                {hostOwnedAvailable > 0 && hostRequiredPacks > 0 && (
                  <div className={s.switchRow}>
                    <span className={s.switchLabel}>
                      Use my owned packs first ({hostOwnedAvailable} owned)
                    </span>
                    <SettingSwitch
                      label="Use my owned packs first"
                      checked={useOwnedPacksFirst}
                      onCheckedChange={setUseOwnedPacksFirst}
                    />
                  </div>
                )}

                {primaryPack && hostRequiredPacks > 0 && (
                  <div className={s.packCostSummary}>
                    <span>
                      {hostOwnedUsed > 0 && hostSupplyNeeded > 0
                        ? `Your packs: ${hostOwnedUsed} owned + ${hostSupplyNeeded} from Supply`
                        : hostOwnedUsed > 0
                          ? `Your packs: ${hostOwnedUsed} from your collection`
                          : `Your packs: ${hostSupplyNeeded} from Supply`}
                    </span>
                    {hostSupplyCost > 0 && (
                      <span className={s.packCostValue}>
                        <span>{hostSupplyCost.toLocaleString()}</span>
                        <img
                          src={COIN_ICON_SRC}
                          alt=""
                          aria-hidden="true"
                          className={s.packOptionCoin}
                        />
                      </span>
                    )}
                  </div>
                )}
              </>
            )}

            <div className={s.modalField}>
              <div className={s.packCardHeader}>
                <span className={s.modalFieldLabel}>
                  {topMode === "limited" ? "Additional entry fee" : "Entry fee"}
                </span>
                {tradeRestricted && (
                  <span className={s.feeLockedHint}>Locked · New account</span>
                )}
              </div>
              <TextField
                label={
                  topMode === "limited" ? "Additional entry fee" : "Entry fee"
                }
                hideLabel
                treatment="compact-form"
                type="number"
                min={0}
                max={100000}
                value={tradeRestricted ? "0" : prizeFee}
                disabled={tradeRestricted}
                onValueChange={setPrizeFee}
                leading={
                  topMode === "limited" ? (
                    <span className={s.entryFeePlus} aria-hidden="true">
                      +
                    </span>
                  ) : undefined
                }
                trailing={
                  <img
                    src={COIN_ICON_SRC}
                    alt="Spellwake coins"
                    className={s.coinFieldIcon}
                  />
                }
              />
            </div>

            {/* Prize pool (packs from Supply or host collection — never coins) */}
            <hr className={s.rulesSlitDivider} />
            <div className={s.prizePoolSection}>
              <div className={s.prizePoolHeader}>
                <span className={s.modalFieldLabel}>Prize pool</span>
                {prizeSourceOptions.length > 0 && prizeSlots.length < 6 && (
                  <ActionButton
                    treatment="compact-form"
                    onClick={handleAddPrizeSlot}
                  >
                    <Plus size={13} aria-hidden="true" />
                    <span>Add prize</span>
                  </ActionButton>
                )}
              </div>

              {prizeSlots.length === 0 ? (
                <p className={s.readOnlyNote}>
                  No prizes set. Add booster packs from Supply or items from your collection.
                </p>
              ) : (
                <div className={s.prizeSlotList}>
                  {prizeSlots.map((slot) => {
                    const isSupply = slot.sourceKind === "supply_purchase";
                    const itemOpts = isSupply ? packOptions : hostAssetOptions;
                    return (
                      <div key={slot.id} className={s.prizeSlotCard}>
                        <div className={s.prizeSlotTopRow}>
                          <SelectMenu
                            label="Rank"
                            value={slot.targetRank}
                            options={PRIZE_RANK_OPTIONS}
                            onValueChange={(next) =>
                              setPrizeSlots((prev) =>
                                prev.map((p) =>
                                  p.id === slot.id ? { ...p, targetRank: next } : p,
                                ),
                              )
                            }
                          />
                          <SelectMenu
                            label="Prize source"
                            value={slot.sourceKind}
                            options={prizeSourceOptions}
                            onValueChange={(next) => {
                              const nextKind = next as "supply_purchase" | "host_asset";
                              const nextItem =
                                nextKind === "supply_purchase"
                                  ? (defaultPack?.id ?? "")
                                  : (hostPrizeAssets[0]?.assetDefinitionId ?? "");
                              setPrizeSlots((prev) =>
                                prev.map((p) =>
                                  p.id === slot.id
                                    ? { ...p, sourceKind: nextKind, itemId: nextItem }
                                    : p,
                                ),
                              );
                            }}
                          />
                          <SelectMenu
                            label="Quantity"
                            value={slot.quantity}
                            options={PRIZE_QTY_OPTIONS}
                            onValueChange={(next) =>
                              setPrizeSlots((prev) =>
                                prev.map((p) =>
                                  p.id === slot.id ? { ...p, quantity: next } : p,
                                ),
                              )
                            }
                          />
                          <button
                            type="button"
                            className={s.prizeRemoveBtn}
                            aria-label="Remove prize"
                            onClick={() =>
                              setPrizeSlots((prev) =>
                                prev.filter((p) => p.id !== slot.id),
                              )
                            }
                          >
                            <X size={14} aria-hidden="true" />
                          </button>
                        </div>
                        <SelectMenu
                          label="Prize item"
                          searchable
                          searchPlaceholder={
                            isSupply ? "Search Supply packs…" : "Search my collection…"
                          }
                          value={slot.itemId}
                          options={itemOpts}
                          onValueChange={(next) =>
                            setPrizeSlots((prev) =>
                              prev.map((p) =>
                                p.id === slot.id ? { ...p, itemId: next } : p,
                              ),
                            )
                          }
                          disabled={itemOpts.length === 0}
                        />
                      </div>
                    );
                  })}
                </div>
              )}

              {supplyPrizeCost > 0 && (
                <div className={s.packCostSummary}>
                  <span>Supply prize cost</span>
                  <span className={s.packCostValue}>
                    <span>{supplyPrizeCost.toLocaleString()}</span>
                    <img
                      src={COIN_ICON_SRC}
                      alt=""
                      aria-hidden="true"
                      className={s.packOptionCoin}
                    />
                  </span>
                </div>
              )}
            </div>
          </section>
        )}

        {/* Very bottom: Host as spectator */}
        <div className={s.bottomMiscRow}>
          <span className={s.switchLabel}>Host as spectator</span>
          <SettingSwitch
            label="Host as spectator"
            checked={hostIsSpectator}
            onCheckedChange={setHostIsSpectator}
          />
        </div>

        <div className={s.modalFooter}>
          <ActionButton treatment="compact-form" onClick={onClose}>
            Cancel
          </ActionButton>
          <ActionButton
            emphasis="primary"
            treatment="form"
            pending={submitting}
            disabled={!selectedProfile || missingCube || missingPack}
            onClick={handleSubmit}
          >
            <span>Create Table</span>
            <ArrowRight size={15} aria-hidden="true" />
          </ActionButton>
        </div>
      </div>
    </Dialog>
  );
}
