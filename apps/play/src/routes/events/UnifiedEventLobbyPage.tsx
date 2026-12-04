/**
 * UI_STATUS: NEEDS REWORK — POOR DESIGN (DO NOT USE AS A DESIGN REFERENCE).
 * User review: Direction is fine-ish, but the layout is overly cluttered and must be cleaned up
 * into a quiet Tables browse/host surface and a calm, focused Event Lobby.
 */
import { useMemo, useState, type ReactElement } from "react";
import { useNavigate } from "react-router-dom";
import { ActionButton, SettingSwitch, toast } from "@spellwake/ui";
import { ChevronLeft, Copy, Plus, UsersRound } from "@spellwake/ui/icons";
import type {
  EventCardSource,
  EventPlayMode,
  EventTournamentStructure,
  EventVisibility,
} from "@spellwake/application-contracts";
import * as s from "./events.css";

type VariantProfile =
  | "duel_1v1"
  | "ffa_commander"
  | "two_headed_giant"
  | "emperor_3v3"
  | "archenemy_1v3"
  | "kingdoms";

interface LobbySeat {
  seatIndex: number;
  kind: "human" | "ai" | "open";
  name: string;
  isHost?: boolean;
  aiTier?: "normal" | "advanced" | undefined;
  teamRef: "Team A" | "Team B" | null;
  roleLabel?: string;
  ownedPacksUsed?: number;
  ready: boolean;
}

interface PrizeSlotItem {
  id: string;
  targetRank: number;
  sourceKind: "supply_purchase" | "host_asset";
  itemName: string;
  quantity: number;
  unitSupplyCoins: number;
}

const STRUCTURE_OPTIONS: readonly { value: EventTournamentStructure; label: string }[] = [
  { value: "single_match", label: "Single Match" },
  { value: "swiss", label: "Swiss" },
  { value: "single_elimination", label: "Single Elimination" },
  { value: "round_robin", label: "Round Robin" },
  { value: "multiplayer_pods", label: "Multiplayer Pods" },
];

const CARD_SOURCE_OPTIONS: readonly { value: EventCardSource; label: string }[] = [
  { value: "constructed", label: "Constructed" },
  { value: "booster_draft", label: "Booster Draft" },
  { value: "sealed_deck", label: "Sealed" },
  { value: "cube_draft", label: "Cube" },
];

const VARIANT_OPTIONS: readonly { value: VariantProfile; label: string; defaultSeats: number }[] = [
  { value: "duel_1v1", label: "1v1", defaultSeats: 8 },
  { value: "ffa_commander", label: "2–6p FFA / Commander", defaultSeats: 4 },
  { value: "two_headed_giant", label: "2HG (2v2)", defaultSeats: 4 },
  { value: "emperor_3v3", label: "Emperor (3v3)", defaultSeats: 6 },
  { value: "archenemy_1v3", label: "Archenemy (1v3)", defaultSeats: 4 },
  { value: "kingdoms", label: "Kingdoms (5–6p)", defaultSeats: 6 },
];

const SCHEME_DECKS = [
  "Nicol Bolas: Schemes of Ruin",
  "Phyrexian Dominion Schemes",
  "Duskmourn House of Dread",
] as const;

const ENTRY_PACK_UNIT_COINS = 400;
const REQUIRED_PACKS_PER_PLAYER = 3;

export interface UnifiedEventLobbyPageProps {
  initialMode?: EventPlayMode;
  initialTitle?: string | undefined;
  onStartEvent?: (() => Promise<{ ok: boolean; message?: string }>) | undefined;
}

export function UnifiedEventLobbyPage({
  initialMode = "collection",
  initialTitle,
  onStartEvent,
}: UnifiedEventLobbyPageProps): ReactElement {
  const navigate = useNavigate();

  const [playMode, setPlayMode] = useState<EventPlayMode>(initialMode);
  const [title, setTitle] = useState(
    initialTitle ?? "Friday Night Bloomburrow Keeper Draft",
  );
  const [structure, setStructure] = useState<EventTournamentStructure>("swiss");
  const [cardSource, setCardSource] = useState<EventCardSource>("booster_draft");
  const [variant, setVariant] = useState<VariantProfile>("duel_1v1");
  const [visibility, setVisibility] = useState<EventVisibility>("invite_only");
  const [inviteCode] = useState("SW-BLB-8492");
  const [targetSeats, setTargetSeats] = useState<number>(8);
  const [hostIsSpectator, setHostIsSpectator] = useState<boolean>(false);
  const [planechaseEnabled, setPlanechaseEnabled] = useState<boolean>(false);
  const [rangeOfInfluence, setRangeOfInfluence] = useState<number | null>(null);
  const [schemeDeck, setSchemeDeck] = useState<string>(SCHEME_DECKS[0]);
  const [selectedCube, setSelectedCube] = useState<string>("Moonlit Commander Cube (360)");

  // Economy & Fee state
  const [useOwnedPacks, setUseOwnedPacks] = useState<boolean>(true);
  const [ownedPacksAvailable] = useState<number>(2);
  const [hostExtraFeeCoins, setHostExtraFeeCoins] = useState<number>(100);
  const [newBotTier, setNewBotTier] = useState<"normal" | "advanced">("normal");
  const [isStarting, setIsStarting] = useState(false);
  const [joinCodeInput, setJoinCodeInput] = useState("");

  const [prizeSlots, setPrizeSlots] = useState<PrizeSlotItem[]>([
    {
      id: "p1",
      targetRank: 1,
      sourceKind: "supply_purchase",
      itemName: "Bloomburrow Play Booster",
      quantity: 6,
      unitSupplyCoins: 400,
    },
    {
      id: "p2",
      targetRank: 2,
      sourceKind: "supply_purchase",
      itemName: "Bloomburrow Play Booster",
      quantity: 4,
      unitSupplyCoins: 400,
    },
    {
      id: "p3",
      targetRank: 3,
      sourceKind: "supply_purchase",
      itemName: "Bloomburrow Play Booster",
      quantity: 2,
      unitSupplyCoins: 400,
    },
  ]);

  const [seats, setSeats] = useState<LobbySeat[]>([
    { seatIndex: 0, kind: "human", name: "Aaron", isHost: true, teamRef: "Team A", ownedPacksUsed: 2, ready: true },
    { seatIndex: 1, kind: "human", name: "Morgan", teamRef: "Team A", ownedPacksUsed: 3, ready: true },
    { seatIndex: 2, kind: "human", name: "Riley", teamRef: "Team B", ownedPacksUsed: 0, ready: true },
    { seatIndex: 3, kind: "human", name: "Sam", teamRef: "Team B", ownedPacksUsed: 1, ready: true },
    { seatIndex: 4, kind: "human", name: "Alex", teamRef: "Team A", ownedPacksUsed: 0, ready: false },
    { seatIndex: 5, kind: "ai", name: "Archivist Bot", aiTier: "advanced", teamRef: "Team B", ready: true },
    { seatIndex: 6, kind: "open", name: "Open Seat", teamRef: "Team A", ready: false },
    { seatIndex: 7, kind: "open", name: "Open Seat", teamRef: "Team B", ready: false },
  ]);

  const activeSeats = useMemo(() => {
    const sliced = seats.slice(0, targetSeats);
    while (sliced.length < targetSeats) {
      sliced.push({
        seatIndex: sliced.length,
        kind: "open",
        name: "Open Seat",
        teamRef: sliced.length % 2 === 0 ? "Team A" : "Team B",
        ready: false,
      });
    }
    return sliced;
  }, [seats, targetSeats]);

  const filledCount = activeSeats.filter((seat) => seat.kind !== "open").length;
  const hasBots = activeSeats.some((seat) => seat.kind === "ai");
  const isTeamVariant = variant === "two_headed_giant" || variant === "emperor_3v3";
  const supportsRoi = variant === "ffa_commander" || variant === "emperor_3v3" || variant === "kingdoms";
  const isPackEvent = cardSource === "booster_draft" || cardSource === "sealed_deck";

  // 3-Part Fee Breakdown Math (Collection Play vs Open Play)
  const ownedUsed = playMode === "collection" && isPackEvent && useOwnedPacks
    ? Math.min(ownedPacksAvailable, REQUIRED_PACKS_PER_PLAYER)
    : 0;
  const missingPacks = playMode === "collection" && isPackEvent
    ? Math.max(0, REQUIRED_PACKS_PER_PLAYER - ownedUsed)
    : 0;
  const entryFeeCoins = missingPacks * ENTRY_PACK_UNIT_COINS;

  const totalSupplyPrizeCoins = useMemo(
    () =>
      playMode === "collection"
        ? prizeSlots
            .filter((p) => p.sourceKind === "supply_purchase")
            .reduce((sum, p) => sum + p.quantity * p.unitSupplyCoins, 0)
        : 0,
    [playMode, prizeSlots],
  );
  const prizeFeePerPlayerCoins =
    playMode === "collection" ? Math.ceil(totalSupplyPrizeCoins / Math.max(2, targetSeats)) : 0;
  const effectiveHostFee = playMode === "collection" ? Math.max(0, hostExtraFeeCoins) : 0;
  const totalJoinCoins = playMode === "collection"
    ? entryFeeCoins + prizeFeePerPlayerCoins + effectiveHostFee
    : 0;

  const handleAddBot = (seatIndex?: number): void => {
    const idx =
      seatIndex !== undefined
        ? seatIndex
        : activeSeats.findIndex((seat) => seat.kind === "open");
    if (idx < 0) {
      toast.error("All seats are currently filled.");
      return;
    }
    setSeats((prev) => {
      const next = [...prev];
      while (next.length <= idx) {
        next.push({
          seatIndex: next.length,
          kind: "open",
          name: "Open Seat",
          teamRef: next.length % 2 === 0 ? "Team A" : "Team B",
          ready: false,
        });
      }
      const target = next[idx];
      if (!target) return next;
      next[idx] = {
        ...target,
        kind: "ai",
        name: newBotTier === "advanced" ? `Vanguard AI #${idx + 1}` : `Spellwake Bot #${idx + 1}`,
        aiTier: newBotTier,
        ready: true,
      };
      return next;
    });
    toast.success(`Added ${newBotTier === "advanced" ? "Advanced" : "Normal"} AI bot to Seat ${idx + 1}`);
  };

  const handleToggleTeam = (seatIndex: number): void => {
    setSeats((prev) =>
      prev.map((seat) =>
        seat.seatIndex === seatIndex
          ? { ...seat, teamRef: seat.teamRef === "Team A" ? "Team B" : "Team A" }
          : seat,
      ),
    );
  };

  const handleRemoveBot = (seatIndex: number): void => {
    setSeats((prev) =>
      prev.map((seat) =>
        seat.seatIndex === seatIndex
          ? { ...seat, kind: "open", name: "Open Seat", aiTier: undefined, ready: false }
          : seat,
      ),
    );
  };

  const applyPrizePreset = (preset: "winner" | "top2" | "top4"): void => {
    const sourceKind = playMode === "collection" ? "supply_purchase" : "host_asset";
    const itemName =
      playMode === "collection" ? "Bloomburrow Play Booster" : "Foil Showcase Promo (Host Collection)";
    if (preset === "winner") {
      setPrizeSlots([
        { id: "p-w1", targetRank: 1, sourceKind, itemName, quantity: 8, unitSupplyCoins: 400 },
      ]);
    } else if (preset === "top2") {
      setPrizeSlots([
        { id: "p-t1", targetRank: 1, sourceKind, itemName, quantity: 6, unitSupplyCoins: 400 },
        { id: "p-t2", targetRank: 2, sourceKind, itemName, quantity: 3, unitSupplyCoins: 400 },
      ]);
    } else {
      setPrizeSlots([
        { id: "p-q1", targetRank: 1, sourceKind, itemName, quantity: 6, unitSupplyCoins: 400 },
        { id: "p-q2", targetRank: 2, sourceKind, itemName, quantity: 4, unitSupplyCoins: 400 },
        { id: "p-q3", targetRank: 3, sourceKind, itemName, quantity: 2, unitSupplyCoins: 400 },
        { id: "p-q4", targetRank: 4, sourceKind, itemName, quantity: 2, unitSupplyCoins: 400 },
      ]);
    }
  };

  const handleStart = async (): Promise<void> => {
    if (filledCount < targetSeats) {
      toast.error(`All ${targetSeats} seats must be filled before starting.`);
      return;
    }
    setIsStarting(true);
    try {
      if (onStartEvent) {
        const res = await onStartEvent();
        if (!res.ok) {
          toast.error(res.message ?? "Could not start event.");
          return;
        }
      }
      toast.success("Event started — locking escrow and opening pods.");
    } finally {
      setIsStarting(false);
    }
  };

  const structureLabel =
    STRUCTURE_OPTIONS.find((o) => o.value === structure)?.label ?? structure;
  const sourceLabel =
    CARD_SOURCE_OPTIONS.find((o) => o.value === cardSource)?.label ?? cardSource;

  return (
    <section className={s.page} aria-label="Unified Event Lobby">
      {/* Shared Lobby Header */}
      <header className={s.head}>
        <div className={s.headLeft}>
          <ActionButton
            treatment="compact-form"
            icon={<ChevronLeft />}
            onClick={() => void navigate("/collection/decks")}
          >
            Back
          </ActionButton>
          <div>
            <h1 className={s.title}>{title}</h1>
            <p className={s.subtitle}>
              {playMode === "collection" ? "Collection Play" : "Open Play"} · {sourceLabel} ·{" "}
              {structureLabel} · {targetSeats} Fixed Seats
            </p>
          </div>
        </div>

        <div className={s.headRight}>
          <div className={s.pillGroup} role="group" aria-label="Play mode">
            <button
              type="button"
              className={s.pill}
              aria-pressed={playMode === "collection"}
              onClick={() => setPlayMode("collection")}
            >
              Collection Play
            </button>
            <button
              type="button"
              className={s.pill}
              aria-pressed={playMode === "open"}
              onClick={() => setPlayMode("open")}
            >
              Open Play
            </button>
          </div>
          <span className={s.timerPill} title="Unfilled lobbies auto-cancel after 30 minutes and release all holds">
            28:14 lobby timeout
          </span>
        </div>
      </header>

      <div className={s.layout}>
        {/* Left Column: Active/Invited Tables Strip + Live Seats + 3-Part Fee Breakdown + Prize Slots */}
        <div className={s.col}>
          <section className={s.panel} aria-label="Active tables and invite join">
            <div className={s.panelHead} style={{ marginBottom: "10px" }}>
              <h2 className={s.panelTitle}>
                Active & Invited Tables
                <span className={s.countTag}>2 open</span>
              </h2>
              <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                <input
                  type="text"
                  aria-label="Join by invite code or link"
                  className={s.selectInput}
                  style={{ width: "185px", height: "32px" }}
                  placeholder="Invite code or link…"
                  value={joinCodeInput}
                  onChange={(e) => setJoinCodeInput(e.target.value)}
                />
                <ActionButton
                  treatment="compact-form"
                  onClick={() => {
                    if (!joinCodeInput.trim()) {
                      toast.error("Enter an invite code or lobby link.");
                      return;
                    }
                    toast.success(`Joining table ${joinCodeInput.trim()}`);
                    setJoinCodeInput("");
                  }}
                >
                  Join
                </ActionButton>
              </div>
            </div>
            <div className={s.pillGroup}>
              <span className={s.badge} data-tone="ready">
                Active · {title} ({filledCount}/{targetSeats})
              </span>
              <span className={s.badge}>
                Invited · Commander Pod (Bracket 4 · 3/4)
              </span>
            </div>
          </section>

          <section className={s.panel} aria-label="Lobby seats">
            <div className={s.panelHead}>
              <h2 className={s.panelTitle}>
                Seats
                <span className={s.countTag}>
                  {filledCount} / {targetSeats} filled
                </span>
              </h2>
              <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                {visibility === "invite_only" && (
                  <span className={s.inviteBox}>
                    <span>{inviteCode}</span>
                    <button
                      type="button"
                      className={s.pill}
                      style={{ height: "22px", padding: "0 7px" }}
                      onClick={() => {
                        void navigator.clipboard.writeText(inviteCode);
                        toast.success("Invite code copied");
                      }}
                    >
                      <Copy style={{ width: "12px", height: "12px" }} />
                    </button>
                  </span>
                )}
                <select
                  aria-label="AI bot tier"
                  className={s.selectInput}
                  style={{ height: "32px" }}
                  value={newBotTier}
                  onChange={(e) => setNewBotTier(e.target.value as "normal" | "advanced")}
                >
                  <option value="normal">Normal AI (Unlimited)</option>
                  <option value="advanced">Advanced AI (3/5 left today)</option>
                </select>
                <ActionButton
                  treatment="compact-form"
                  icon={<UsersRound />}
                  disabled={filledCount >= targetSeats}
                  onClick={() => handleAddBot()}
                >
                  + AI Bot Seat
                </ActionButton>
              </div>
            </div>

            <ul className={s.seatList}>
              {activeSeats.map((seat) => (
                <li key={seat.seatIndex} className={s.seatRow} data-kind={seat.kind}>
                  <span className={s.seatIndex}>{seat.seatIndex + 1}</span>
                  <div style={{ minWidth: 0 }}>
                    <span className={s.seatName}>
                      {seat.name}
                      {seat.isHost && !hostIsSpectator ? " · Host" : ""}
                    </span>
                    <span className={s.seatMeta}>
                      {seat.kind === "human" &&
                        (playMode === "collection" && isPackEvent
                          ? `${seat.ownedPacksUsed ?? 0}/${REQUIRED_PACKS_PER_PLAYER} owned packs`
                          : "Ready for pairing")}
                      {seat.kind === "ai" &&
                        `${seat.aiTier === "advanced" ? "Advanced" : "Normal"} AI · Host-sponsored hold`}
                      {seat.kind === "open" && "Waiting for player or AI bot"}
                    </span>
                  </div>

                  {isTeamVariant && seat.teamRef && (
                    <button
                      type="button"
                      className={s.badge}
                      data-tone={seat.teamRef === "Team A" ? "teamA" : "teamB"}
                      style={{ cursor: "pointer" }}
                      onClick={() => handleToggleTeam(seat.seatIndex)}
                      title="Click to switch team"
                    >
                      {seat.teamRef}
                    </button>
                  )}

                  {variant === "archenemy_1v3" && (
                    <span
                      className={s.badge}
                      data-tone={seat.seatIndex === 0 ? "teamB" : "teamA"}
                    >
                      {seat.seatIndex === 0 ? "Archenemy" : "Coalition"}
                    </span>
                  )}

                  {seat.kind === "open" ? (
                    <button
                      type="button"
                      className={s.pill}
                      onClick={() => handleAddBot(seat.seatIndex)}
                    >
                      Fill Bot
                    </button>
                  ) : seat.kind === "ai" ? (
                    <button
                      type="button"
                      className={s.pill}
                      onClick={() => handleRemoveBot(seat.seatIndex)}
                    >
                      Remove
                    </button>
                  ) : (
                    <span className={s.badge} data-tone={seat.ready ? "ready" : undefined}>
                      {seat.ready ? "Ready" : "Picking deck"}
                    </span>
                  )}
                </li>
              ))}
            </ul>

            <p className={s.subtleNote}>
              {hostIsSpectator
                ? "Spectator Host mode active — you are organizing and casting without occupying a player seat."
                : "Fixed seat count: all seats must fill (humans or AI bots) before the event starts."}
            </p>
          </section>

          {/* Placement-Assigned Prize Slots */}
          <section className={s.panel} aria-label="Prize pool slots">
            <div className={s.panelHead}>
              <h2 className={s.panelTitle}>Placement-Assigned Prizes</h2>
              <div className={s.pillGroup}>
                <button
                  type="button"
                  className={s.pill}
                  onClick={() => applyPrizePreset("winner")}
                >
                  Winner Takes All
                </button>
                <button
                  type="button"
                  className={s.pill}
                  onClick={() => applyPrizePreset("top2")}
                >
                  Top 2
                </button>
                <button
                  type="button"
                  className={s.pill}
                  onClick={() => applyPrizePreset("top4")}
                >
                  Top 4
                </button>
              </div>
            </div>

            <div className={s.configStack}>
              {prizeSlots.map((slot) => (
                <div key={slot.id} className={s.prizeRow}>
                  <span className={s.rankPill}>Rank #{slot.targetRank}</span>
                  <div>
                    <span className={s.seatName}>
                      {slot.quantity}× {slot.itemName}
                    </span>
                    <span className={s.seatMeta}>
                      {slot.sourceKind === "supply_purchase"
                        ? "Supply Shop reservation"
                        : "Host Collection escrow"}
                    </span>
                  </div>
                  <span className={s.badge}>
                    {slot.sourceKind === "supply_purchase" ? "Supply" : "Host Asset"}
                  </span>
                  <button
                    type="button"
                    className={s.pill}
                    aria-label={`Remove rank ${slot.targetRank} prize`}
                    onClick={() =>
                      setPrizeSlots((prev) => prev.filter((p) => p.id !== slot.id))
                    }
                  >
                    ×
                  </button>
                </div>
              ))}
              <div>
                <ActionButton
                  treatment="compact-form"
                  icon={<Plus />}
                  onClick={() =>
                    setPrizeSlots((prev) => [
                      ...prev,
                      {
                        id: `p-${Date.now()}`,
                        targetRank: prev.length + 1,
                        sourceKind: playMode === "collection" ? "supply_purchase" : "host_asset",
                        itemName:
                          playMode === "collection"
                            ? "Bloomburrow Play Booster"
                            : "Host Collection Single",
                        quantity: 1,
                        unitSupplyCoins: 400,
                      },
                    ])
                  }
                >
                  Add prize slot
                </ActionButton>
              </div>
            </div>

            <p className={s.subtleNote}>
              Player-hosted events award cards or sealed products only (never coins).
              {hasBots
                ? " AI bots are seated: if a bot finishes in a prize rank, the bot eats the prize."
                : ""}
            </p>
          </section>
        </div>

        {/* Right Column: Unified Event Configurator */}
        <aside className={s.col} aria-label="Event configuration">
          <section className={s.panel}>
            <div className={s.panelHead}>
              <h2 className={s.panelTitle}>Event Configuration</h2>
            </div>

            <div className={s.configStack}>
              <div>
                <span className={s.configLabel}>Tournament Structure (Synchronous)</span>
                <div className={s.pillGroup} style={{ marginTop: "8px" }}>
                  {STRUCTURE_OPTIONS.map((opt) => (
                    <button
                      key={opt.value}
                      type="button"
                      className={s.pill}
                      aria-pressed={structure === opt.value}
                      onClick={() => setStructure(opt.value)}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </div>

              <div>
                <span className={s.configLabel}>Card Source</span>
                <div className={s.pillGroup} style={{ marginTop: "8px" }}>
                  {CARD_SOURCE_OPTIONS.map((opt) => (
                    <button
                      key={opt.value}
                      type="button"
                      className={s.pill}
                      aria-pressed={cardSource === opt.value}
                      onClick={() => {
                        setCardSource(opt.value);
                        if (opt.value === "cube_draft") {
                          setTitle("Moonlit Commander Cube Pod");
                        } else if (opt.value === "booster_draft") {
                          setTitle("Friday Night Bloomburrow Keeper Draft");
                        }
                      }}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </div>

              {cardSource === "cube_draft" && (
                <div className={s.configRow}>
                  <span className={s.configLabel}>Host Cube</span>
                  <select
                    aria-label="Host cube"
                    className={s.selectInput}
                    value={selectedCube}
                    onChange={(e) => setSelectedCube(e.target.value)}
                  >
                    <option value="Moonlit Commander Cube (360)">
                      Moonlit Commander Cube (360)
                    </option>
                    <option value="Collection Synergy Cube (210)">
                      Collection Synergy Cube (210)
                    </option>
                  </select>
                </div>
              )}

              <div>
                <span className={s.configLabel}>Table Profile & Variants</span>
                <div className={s.pillGroup} style={{ marginTop: "8px" }}>
                  {VARIANT_OPTIONS.map((opt) => (
                    <button
                      key={opt.value}
                      type="button"
                      className={s.pill}
                      aria-pressed={variant === opt.value}
                      onClick={() => {
                        setVariant(opt.value);
                        setTargetSeats(opt.defaultSeats);
                        if (opt.value === "emperor_3v3" || opt.value === "kingdoms") {
                          setRangeOfInfluence(1);
                        } else {
                          setRangeOfInfluence(null);
                        }
                      }}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </div>

              {variant === "archenemy_1v3" && (
                <div className={s.configRow}>
                  <span className={s.configLabel}>
                    Scheme Deck
                    <span className={s.configSub}>Assigned to Seat 1 (Archenemy)</span>
                  </span>
                  <select
                    aria-label="Archenemy scheme deck"
                    className={s.selectInput}
                    value={schemeDeck}
                    onChange={(e) => setSchemeDeck(e.target.value)}
                  >
                    {SCHEME_DECKS.map((deck) => (
                      <option key={deck} value={deck}>
                        {deck}
                      </option>
                    ))}
                  </select>
                </div>
              )}

              {supportsRoi && (
                <div className={s.configRow}>
                  <span className={s.configLabel}>
                    Range of Influence
                    <span className={s.configSub}>Active for 4–6 player tables</span>
                  </span>
                  <select
                    aria-label="Range of influence"
                    className={s.selectInput}
                    value={rangeOfInfluence === null ? "unlimited" : String(rangeOfInfluence)}
                    onChange={(e) =>
                      setRangeOfInfluence(
                        e.target.value === "unlimited" ? null : Number(e.target.value),
                      )
                    }
                  >
                    <option value="unlimited">Unlimited</option>
                    <option value="1">1 seat (Emperor default)</option>
                    <option value="2">2 seats</option>
                  </select>
                </div>
              )}

              <div className={s.configRow}>
                <span className={s.configLabel}>
                  Planechase
                  <span className={s.configSub}>Shared Planar deck & planar die</span>
                </span>
                <SettingSwitch
                  label="Planechase"
                  checked={planechaseEnabled}
                  onCheckedChange={setPlanechaseEnabled}
                />
              </div>

              <div className={s.configRow}>
                <span className={s.configLabel}>Visibility</span>
                <select
                  aria-label="Lobby visibility"
                  className={s.selectInput}
                  value={visibility}
                  onChange={(e) => setVisibility(e.target.value as EventVisibility)}
                >
                  <option value="open">Public Lobby</option>
                  <option value="friends_only">Friends Only</option>
                  <option value="invite_only">Invite Only (Code)</option>
                </select>
              </div>

              <div className={s.configRow}>
                <span className={s.configLabel}>
                  Fixed Target Seats
                  <span className={s.configSub}>All seats must fill to start</span>
                </span>
                <select
                  aria-label="Target seats"
                  className={s.selectInput}
                  value={targetSeats}
                  onChange={(e) => setTargetSeats(Number(e.target.value))}
                >
                  {[2, 4, 6, 8, 16].map((n) => (
                    <option key={n} value={n}>
                      {n} Players
                    </option>
                  ))}
                </select>
              </div>

              <div className={s.configRow} style={{ borderBottom: 0, paddingBottom: 0 }}>
                <span className={s.configLabel}>
                  Non-playing Spectator Host
                  <span className={s.configSub}>Organize & cast with zero-delay view</span>
                </span>
                <SettingSwitch
                  label="Non-playing Spectator Host"
                  checked={hostIsSpectator}
                  onCheckedChange={setHostIsSpectator}
                />
              </div>
            </div>
          </section>

          {/* 3-Part Fee Breakdown */}
          <section className={s.panel} aria-label="Entry and fee breakdown">
            <div className={s.panelHead}>
              <h2 className={s.panelTitle}>Entry & Fee Breakdown</h2>
              <span className={s.badge}>
                {playMode === "collection" ? "Collection Escrow" : "Always Free Entry"}
              </span>
            </div>

            {playMode === "open" ? (
              <div className={s.feeGrid}>
                <div className={s.feeRow}>
                  <span>Open Play Entry Fee</span>
                  <span>0 coins</span>
                </div>
                <div className={s.feeRow}>
                  <span>Host Extra Fee</span>
                  <span>Disabled in Open Play</span>
                </div>
                <div className={s.feeTotal}>
                  <span>Total Player Entry</span>
                  <span>Free</span>
                </div>
              </div>
            ) : (
              <div className={s.feeGrid}>
                {isPackEvent && (
                  <div className={s.configRow}>
                    <span className={s.configLabel}>
                      Use owned packs ({ownedPacksAvailable} in Collection)
                      <span className={s.configSub}>
                        Subsidizes Entry Fee only — never the Prize Fee
                      </span>
                    </span>
                    <SettingSwitch
                      label="Use owned packs"
                      checked={useOwnedPacks}
                      onCheckedChange={setUseOwnedPacks}
                    />
                  </div>
                )}

                <div className={s.feeRow}>
                  <span>
                    1. Entry Fee{" "}
                    {isPackEvent
                      ? `(${ownedUsed} owned + ${missingPacks} Supply × ${ENTRY_PACK_UNIT_COINS})`
                      : "(Constructed / Cube)"}
                  </span>
                  <span>{entryFeeCoins.toLocaleString()} coins</span>
                </div>

                <div className={s.feeRow}>
                  <span>2. Prize Fee (Supply pool ÷ {targetSeats}, non-subsidizable)</span>
                  <span>{prizeFeePerPlayerCoins.toLocaleString()} coins</span>
                </div>

                <div className={s.feeRow}>
                  <span>3. Host Extra Fee (100% to host · 0% platform fee)</span>
                  <input
                    type="number"
                    aria-label="Host extra fee coins"
                    min={0}
                    step={50}
                    className={s.numInput}
                    value={hostExtraFeeCoins}
                    onChange={(e) =>
                      setHostExtraFeeCoins(Math.max(0, Number(e.target.value) || 0))
                    }
                  />
                </div>

                <div className={s.feeTotal}>
                  <span>Total Per Player</span>
                  <span>{totalJoinCoins.toLocaleString()} coins</span>
                </div>
              </div>
            )}
          </section>

          <div className={s.footer}>
            <ActionButton
              onClick={() => toast("Lobby canceled — all holds released.")}
            >
              Cancel lobby
            </ActionButton>
            <ActionButton
              emphasis="primary"
              pending={isStarting}
              disabled={filledCount < targetSeats}
              onClick={() => void handleStart()}
            >
              {filledCount < targetSeats
                ? `Waiting (${filledCount}/${targetSeats})`
                : "Start event"}
            </ActionButton>
          </div>
        </aside>
      </div>
    </section>
  );
}
