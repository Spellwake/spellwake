// TODO(legacy-ui): Legacy UI — rework onto shared CardFace/CardPreviewStage, TaskHeader, and obsidian-glass tokens (remove inline styles and hard-coded chrome).
/**
 * UI_STATUS: NEEDS REWORK — POOR DESIGN (DO NOT USE AS A DESIGN REFERENCE).
 * User review: Direction is fine-ish, but must be completely cleaned up with real card faces,
 * uncluttered header chrome, and Spellwake's atmospheric tabletop restraint.
 */
import { useEffect, useMemo, useState, type ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { ActionButton, toast } from "@spellwake/ui";
import {
  ArrowLeft,
  ArrowRight,
  ChevronLeft,
  ShieldCheck,
} from "@spellwake/ui/icons";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import {
  DEMO_DRAFTED_POOL,
  DEMO_PACK_CARDS,
  type EventCard,
  type LimitedColor,
} from "./event-demo-data";
import * as s from "./event-surfaces.css";

type DraftPickMode = "one_pick" | "two_pick" | "pick_and_burn";
type PoolGroupBy = "mana_value" | "color";

const COLOR_LABELS: Record<LimitedColor, string> = {
  W: "White",
  U: "Blue",
  B: "Black",
  R: "Red",
  G: "Green",
  M: "Multi",
  C: "Colorless",
  L: "Lands",
};

function ManaCost({ cost }: { cost: readonly string[] }): ReactElement | null {
  if (cost.length === 0) return null;
  return (
    <span className={s.manaCost}>
      {cost.map((sym, idx) => (
        <img key={`${sym}-${idx}`} src={manaSymbolUrl(sym)} alt={sym} />
      ))}
    </span>
  );
}

function formatClock(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  const m = Math.floor(safe / 60);
  const sec = safe % 60;
  return `${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
}

export function EventDraftPage(): ReactElement {
  const navigate = useNavigate();
  const { eventId } = useParams();
  const [searchParams] = useSearchParams();
  const isDemo = import.meta.env.DEV && searchParams.get("preview") === "demo";

  const [packNumber, setPackNumber] = useState(1);
  const [pickNumber, setPickNumber] = useState(4);
  const [pickMode, setPickMode] = useState<DraftPickMode>("one_pick");
  const [blindPods] = useState(true);
  const [timeoutStrikes, setTimeoutStrikes] = useState(0);
  const [secondsLeft, setSecondsLeft] = useState(42);

  const [packCards, setPackCards] = useState<EventCard[]>(() => [...DEMO_PACK_CARDS]);
  const [draftedPool, setDraftedPool] = useState<EventCard[]>(() => [...DEMO_DRAFTED_POOL]);
  const [inspectedId, setInspectedId] = useState<string>(DEMO_PACK_CARDS[0]?.id ?? "");
  const [selectedPickIds, setSelectedPickIds] = useState<string[]>([
    DEMO_PACK_CARDS[0]?.id ?? "",
  ]);
  const [selectedBurnId, setSelectedBurnId] = useState<string | null>(null);

  const [poolGroupBy, setPoolGroupBy] = useState<PoolGroupBy>("mana_value");
  const [poolColorFilter, setPoolColorFilter] = useState<LimitedColor | "ALL">("ALL");

  const isFastPick = timeoutStrikes >= 2;
  const passingLeft = packNumber % 2 === 1;

  useEffect(() => {
    if (isDemo) return;
    const timer = window.setInterval(() => {
      setSecondsLeft((prev) => (prev > 0 ? prev - 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [isDemo]);

  const inspectedCard = useMemo(
    () =>
      packCards.find((c) => c.id === inspectedId) ??
      draftedPool.find((c) => c.id === inspectedId) ??
      packCards[0] ??
      null,
    [packCards, draftedPool, inspectedId],
  );

  const handleModeSwitch = (nextMode: DraftPickMode): void => {
    setPickMode(nextMode);
    setSelectedPickIds(packCards[0] ? [packCards[0].id] : []);
    setSelectedBurnId(
      nextMode === "pick_and_burn" && packCards[1] ? packCards[1].id : null,
    );
  };

  const handleTileClick = (card: EventCard): void => {
    setInspectedId(card.id);

    if (pickMode === "one_pick") {
      setSelectedPickIds([card.id]);
      setSelectedBurnId(null);
      return;
    }

    if (pickMode === "two_pick") {
      setSelectedBurnId(null);
      setSelectedPickIds((prev) => {
        if (prev.includes(card.id)) {
          return prev.filter((id) => id !== card.id);
        }
        if (prev.length >= 2) {
          return [prev[1]!, card.id];
        }
        return [...prev, card.id];
      });
      return;
    }

    // pick_and_burn: first selection is Pick, second distinct selection is Burn
    if (selectedPickIds[0] === card.id) {
      setSelectedPickIds([]);
      return;
    }
    if (selectedBurnId === card.id) {
      setSelectedBurnId(null);
      return;
    }
    if (selectedPickIds.length === 0) {
      setSelectedPickIds([card.id]);
    } else {
      setSelectedBurnId(card.id);
    }
  };

  const canConfirm =
    (pickMode === "one_pick" && selectedPickIds.length === 1) ||
    (pickMode === "two_pick" &&
      selectedPickIds.length === Math.min(2, packCards.length)) ||
    (pickMode === "pick_and_burn" &&
      selectedPickIds.length === 1 &&
      (packCards.length === 1 || selectedBurnId !== null));

  const commitSelection = (overridePickIds?: string[], overrideBurnId?: string | null): void => {
    const picks = overridePickIds ?? selectedPickIds;
    const burn = overrideBurnId !== undefined ? overrideBurnId : selectedBurnId;
    if (picks.length === 0) return;

    const pickedCards = packCards.filter((c) => picks.includes(c.id));
    const removedIds = new Set<string>([...picks, ...(burn ? [burn] : [])]);
    const remaining = packCards.filter((c) => !removedIds.has(c.id));

    setDraftedPool((prev) => [...pickedCards, ...prev]);

    if (remaining.length === 0) {
      if (packNumber < 3) {
        setPackNumber((p) => p + 1);
        setPickNumber(1);
        setPackCards([...DEMO_PACK_CARDS]);
        setInspectedId(DEMO_PACK_CARDS[0]?.id ?? "");
        setSelectedPickIds(DEMO_PACK_CARDS[0] ? [DEMO_PACK_CARDS[0].id] : []);
        setSelectedBurnId(null);
        setSecondsLeft(isFastPick ? 5 : 45);
        toast.success(`Pack ${packNumber + 1} opened`);
      } else {
        toast.success("Draft complete — opening Limited Deckbuilder");
        void navigate(`/events/${eventId ?? "demo-event"}/deckbuild${isDemo ? "?preview=demo" : ""}`);
      }
      return;
    }

    setPackCards(remaining);
    setPickNumber((n) => n + 1);
    setInspectedId(remaining[0]?.id ?? "");
    setSelectedPickIds(remaining[0] ? [remaining[0].id] : []);
    setSelectedBurnId(null);
    setSecondsLeft(isFastPick ? 5 : 42);

    const pickNames = pickedCards.map((c) => c.name).join(" + ");
    if (burn) {
      const burnedCard = packCards.find((c) => c.id === burn);
      toast.success(`Picked ${pickNames} · Burned ${burnedCard?.name ?? "card"}`);
    } else {
      toast.success(`Picked ${pickNames}`);
    }
  };

  const filteredPool = useMemo(
    () =>
      poolColorFilter === "ALL"
        ? draftedPool
        : draftedPool.filter((c) => c.color === poolColorFilter),
    [draftedPool, poolColorFilter],
  );

  const poolBuckets = useMemo(() => {
    if (poolGroupBy === "mana_value") {
      const buckets: { key: string; label: string; cards: EventCard[] }[] = [
        { key: "1", label: "MV 0–1", cards: [] },
        { key: "2", label: "MV 2", cards: [] },
        { key: "3", label: "MV 3", cards: [] },
        { key: "4+", label: "MV 4+", cards: [] },
        { key: "land", label: "Lands", cards: [] },
      ];
      for (const card of filteredPool) {
        if (card.color === "L" || card.typeLine.includes("Land")) {
          buckets[4]!.cards.push(card);
        } else if (card.manaValue <= 1) {
          buckets[0]!.cards.push(card);
        } else if (card.manaValue === 2) {
          buckets[1]!.cards.push(card);
        } else if (card.manaValue === 3) {
          buckets[2]!.cards.push(card);
        } else {
          buckets[3]!.cards.push(card);
        }
      }
      return buckets;
    }

    const buckets: { key: string; label: string; cards: EventCard[] }[] = [
      { key: "W", label: "White", cards: [] },
      { key: "U", label: "Blue", cards: [] },
      { key: "B", label: "Black", cards: [] },
      { key: "R", label: "Red", cards: [] },
      { key: "G", label: "Green & Multi", cards: [] },
    ];
    for (const card of filteredPool) {
      if (card.color === "W") buckets[0]!.cards.push(card);
      else if (card.color === "U") buckets[1]!.cards.push(card);
      else if (card.color === "B") buckets[2]!.cards.push(card);
      else if (card.color === "R") buckets[3]!.cards.push(card);
      else buckets[4]!.cards.push(card);
    }
    return buckets;
  }, [filteredPool, poolGroupBy]);

  const pickModeLabel =
    pickMode === "one_pick"
      ? "1-Pick"
      : pickMode === "two_pick"
        ? "2-Pick"
        : "Pick + Burn";

  const podSeats = Array.from({ length: 8 }, (_, idx) => ({
    seat: idx + 1,
    isSelf: idx === 0,
    waiting: idx === 2 || idx === 5,
    label: blindPods
      ? idx === 0
        ? "Seat 1 (You)"
        : `Seat ${idx + 1}`
      : idx === 0
        ? "Aaron (You)"
        : `Player ${idx + 1}`,
  }));

  return (
    <section className={s.fullPage} aria-label="Event Booster Draft">
      {/* Header Bar */}
      <header className={s.topBar}>
        <div className={s.topLeft}>
          <ActionButton
            treatment="compact-form"
            icon={<ChevronLeft />}
            onClick={() => void navigate(`/events/${eventId ?? "demo-event"}`)}
          >
            Lobby
          </ActionButton>
          <div>
            <h1 className={s.pageTitle}>Friday Night Bloomburrow Keeper Draft</h1>
            <p className={s.pageSub}>
              Pack {packNumber} of 3 · Pick {pickNumber} ·{" "}
              {passingLeft ? "Passing Left" : "Passing Right"}
            </p>
          </div>
          <span className={s.bronzeBadge} data-tone="info">
            {passingLeft ? (
              <ArrowLeft size={12} aria-hidden="true" />
            ) : (
              <ArrowRight size={12} aria-hidden="true" />
            )}
            {passingLeft ? "Pass Left" : "Pass Right"}
          </span>
          <span className={s.bronzeBadge}>{pickModeLabel}</span>
        </div>

        <div className={s.topRight}>
          {isDemo && (
            <div className={s.pillGroup} role="group" aria-label="Demo pick mode">
              <button
                type="button"
                className={s.pill}
                aria-pressed={pickMode === "one_pick"}
                onClick={() => handleModeSwitch("one_pick")}
              >
                1-Pick
              </button>
              <button
                type="button"
                className={s.pill}
                aria-pressed={pickMode === "two_pick"}
                onClick={() => handleModeSwitch("two_pick")}
              >
                2-Pick
              </button>
              <button
                type="button"
                className={s.pill}
                aria-pressed={pickMode === "pick_and_burn"}
                onClick={() => handleModeSwitch("pick_and_burn")}
              >
                Pick + Burn
              </button>
              <button
                type="button"
                className={s.pill}
                aria-pressed={isFastPick}
                onClick={() => {
                  const next = isFastPick ? 0 : 2;
                  setTimeoutStrikes(next);
                  setSecondsLeft(next >= 2 ? 5 : 42);
                }}
              >
                {isFastPick ? "Fast-Pick On" : "5s Warning"}
              </button>
            </div>
          )}

          <span
            className={s.timerChip}
            data-urgent={isFastPick || secondsLeft <= 10 ? "true" : undefined}
            title="Auto-pick triggers on timeout; 2 timeouts reduce timer to 5s fast-pick"
          >
            {formatClock(secondsLeft)}
            {isFastPick ? " · 5s Fast-Pick" : " pick timer"}
          </span>
        </div>
      </header>

      {/* Blind Pod Ring Strip */}
      <div className={s.podStrip} aria-label="Draft pod seats">
        <div className={s.podSeats}>
          {blindPods && (
            <span className={s.bronzeBadge} data-tone="ready">
              <ShieldCheck size={12} aria-hidden="true" />
              Blind Seats
            </span>
          )}
          {podSeats.map((seat) => (
            <span
              key={seat.seat}
              className={s.podSeatPill}
              data-self={seat.isSelf ? "true" : undefined}
            >
              <span
                className={s.seatDot}
                data-waiting={seat.waiting ? "true" : undefined}
              />
              {seat.label}
            </span>
          ))}
        </div>
        <span className={s.pageSub} style={{ margin: 0 }}>
          Identities unlock at Deckbuilding
        </span>
      </div>

      {/* Main Pack Grid + Card Inspector */}
      <div className={s.draftBody}>
        <section className={s.pane} aria-label="Current pack">
          <div className={s.paneHead}>
            <h2 className={s.paneTitle}>
              Pack {packNumber} · Pick {pickNumber}
              <span className={s.obsidianBadge}>×{packCards.length}</span>
            </h2>
            <span className={s.pageSub} style={{ margin: 0 }}>
              {pickMode === "one_pick"
                ? "Click to select · Double-click to pick"
                : pickMode === "two_pick"
                  ? `Select 2 cards (${selectedPickIds.length}/2)`
                  : `1 Pick (${selectedPickIds.length}/1) + 1 Burn (${selectedBurnId ? 1 : 0}/1)`}
            </span>
          </div>

          <div className={s.paneScroll}>
            <div className={s.packGrid}>
              {packCards.map((card) => {
                const isPick = selectedPickIds.includes(card.id);
                const isBurn = selectedBurnId === card.id;
                const isInspected = inspectedCard?.id === card.id;
                return (
                  <button
                    key={card.id}
                    type="button"
                    className={s.draftTile}
                    data-inspected={isInspected ? "true" : undefined}
                    data-pick={isPick ? "true" : undefined}
                    data-burn={isBurn ? "true" : undefined}
                    onClick={() => handleTileClick(card)}
                    onDoubleClick={() => {
                      if (pickMode === "one_pick") {
                        commitSelection([card.id], null);
                      }
                    }}
                  >
                    <div className={s.tileArtBand} data-color={card.color}>
                      <span
                        className={s.rarityDot}
                        data-rarity={card.rarity}
                        title={card.rarity}
                      />
                      <ManaCost cost={card.cost} />
                    </div>
                    <span className={s.tileName}>{card.name}</span>
                    <span className={s.tileType}>{card.typeLine}</span>
                    <div className={s.tileFoot}>
                      <span>{card.powerToughness ?? card.rarity.toUpperCase()}</span>
                      {isPick ? (
                        <span className={s.bronzeBadge} data-tone="ready">
                          Pick
                        </span>
                      ) : isBurn ? (
                        <span className={s.bronzeBadge} data-tone="danger">
                          Burn
                        </span>
                      ) : (
                        <span>MV {card.manaValue}</span>
                      )}
                    </div>
                  </button>
                );
              })}
            </div>
          </div>
        </section>

        {/* Side Card Inspector */}
        <aside className={s.pane} aria-label="Selected card inspector">
          <div className={s.paneHead}>
            <h2 className={s.paneTitle}>Card Preview</h2>
            {inspectedCard && (
              <span className={s.bronzeBadge}>
                {COLOR_LABELS[inspectedCard.color]}
              </span>
            )}
          </div>
          <div className={s.paneScroll} style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
            {inspectedCard ? (
              <>
                <div
                  className={s.tileArtBand}
                  data-color={inspectedCard.color}
                  style={{ height: "112px", padding: "10px 12px" }}
                >
                  <span
                    className={s.rarityDot}
                    data-rarity={inspectedCard.rarity}
                  />
                  <ManaCost cost={inspectedCard.cost} />
                </div>

                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: "8px" }}>
                  <h3 className={s.pageTitle} style={{ fontSize: "19px" }}>
                    {inspectedCard.name}
                  </h3>
                  {inspectedCard.powerToughness && (
                    <span className={s.obsidianBadge}>
                      {inspectedCard.powerToughness}
                    </span>
                  )}
                </div>

                <p className={s.pageSub} style={{ margin: 0 }}>
                  {inspectedCard.typeLine}
                </p>

                <p
                  style={{
                    margin: 0,
                    fontSize: "13px",
                    lineHeight: 1.5,
                    color: "rgba(238, 231, 219, 0.88)",
                  }}
                >
                  {inspectedCard.oracleText}
                </p>

                {inspectedCard.archetypeHint && (
                  <div style={{ display: "flex", gap: "6px", flexWrap: "wrap" }}>
                    <span className={s.bronzeBadge}>
                      {inspectedCard.archetypeHint}
                    </span>
                    <span className={s.bronzeBadge}>
                      {inspectedCard.rarity.charAt(0).toUpperCase() +
                        inspectedCard.rarity.slice(1)}
                    </span>
                  </div>
                )}

                <div style={{ marginTop: "auto", paddingTop: "10px", display: "flex", flexDirection: "column", gap: "8px" }}>
                  <ActionButton
                    emphasis="primary"
                    disabled={!canConfirm}
                    onClick={() => commitSelection()}
                  >
                    {pickMode === "pick_and_burn"
                      ? "Confirm Pick & Burn"
                      : pickMode === "two_pick"
                        ? "Confirm 2 Picks"
                        : "Confirm Pick"}
                  </ActionButton>
                </div>
              </>
            ) : null}
          </div>
        </aside>
      </div>

      {/* Bottom Drafted Pool Strip */}
      <section className={s.poolDrawer} aria-label="Drafted pool">
        <div className={s.poolHead}>
          <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
            <h2 className={s.paneTitle} style={{ fontSize: "15px" }}>
              Drafted Pool
            </h2>
            <span className={s.obsidianBadge}>×{draftedPool.length}</span>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: "10px", flexWrap: "wrap" }}>
            <div className={s.pillGroup} role="group" aria-label="Filter drafted pool by color">
              {(["ALL", "W", "U", "B", "R", "G", "M"] as const).map((col) => (
                <button
                  key={col}
                  type="button"
                  className={s.pill}
                  style={{ height: "24px", padding: "0 8px", fontSize: "11px" }}
                  aria-pressed={poolColorFilter === col}
                  onClick={() => setPoolColorFilter(col)}
                >
                  {col === "ALL" ? "All" : col}
                </button>
              ))}
            </div>
            <div className={s.pillGroup} role="group" aria-label="Group drafted pool">
              <button
                type="button"
                className={s.pill}
                style={{ height: "24px", padding: "0 9px", fontSize: "11px" }}
                aria-pressed={poolGroupBy === "mana_value"}
                onClick={() => setPoolGroupBy("mana_value")}
              >
                By Mana Value
              </button>
              <button
                type="button"
                className={s.pill}
                style={{ height: "24px", padding: "0 9px", fontSize: "11px" }}
                aria-pressed={poolGroupBy === "color"}
                onClick={() => setPoolGroupBy("color")}
              >
                By Color
              </button>
            </div>
          </div>
        </div>

        <div className={s.poolColumns}>
          {poolBuckets.map((bucket) => (
            <div key={bucket.key} className={s.poolCol}>
              <span className={s.poolColLabel}>
                {bucket.label} ({bucket.cards.length})
              </span>
              {bucket.cards.length === 0 ? (
                <span style={{ fontSize: "11px", color: "rgba(189, 181, 167, 0.45)" }}>
                  —
                </span>
              ) : (
                bucket.cards.slice(0, 3).map((card) => (
                  <div key={card.id} className={s.poolItem}>
                    <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>
                      {card.name}
                    </span>
                    <ManaCost cost={card.cost} />
                  </div>
                ))
              )}
            </div>
          ))}
        </div>
      </section>
    </section>
  );
}
