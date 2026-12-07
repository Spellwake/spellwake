// TODO(legacy-ui): Legacy UI — rebuild on shared CardWorkbench (matching DeckBuilder/CubeBuilder) and obsidian-glass tokens (remove inline styles).
/**
 * UI_STATUS: NEEDS REWORK — POOR DESIGN (DO NOT USE AS A DESIGN REFERENCE).
 * User review: Bad design — must be completely reworked to match DeckBuilderPage's card-forward
 * visual craft instead of a dense dark spreadsheet list.
 */
import { useEffect, useMemo, useState, type ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { ActionButton, toast } from "@spellwake/ui";
import { ArrowLeftRight, Check, ChevronLeft } from "@spellwake/ui/icons";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import {
  BASIC_LANDS,
  DEMO_LIMITED_MAINBOARD,
  DEMO_LIMITED_SIDEBOARD,
  type EventCard,
  type LimitedColor,
} from "./event-demo-data";
import * as s from "./event-surfaces.css";

type DeckbuildMode = "post_draft" | "bo3_sideboard";

interface GroupedDeckCard {
  name: string;
  sample: EventCard;
  ids: string[];
}

function groupByName(cards: readonly EventCard[]): GroupedDeckCard[] {
  const map = new Map<string, GroupedDeckCard>();
  for (const card of cards) {
    const existing = map.get(card.name);
    if (existing) {
      existing.ids.push(card.id);
    } else {
      map.set(card.name, { name: card.name, sample: card, ids: [card.id] });
    }
  }
  return [...map.values()].sort(
    (a, b) => a.sample.manaValue - b.sample.manaValue || a.name.localeCompare(b.name),
  );
}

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

export function EventDeckbuildPage(): ReactElement {
  const navigate = useNavigate();
  const { eventId } = useParams();
  const [searchParams] = useSearchParams();
  const isDemo = import.meta.env.DEV && searchParams.get("preview") === "demo";

  const [mode, setMode] = useState<DeckbuildMode>(
    searchParams.get("mode") === "sideboard" ? "bo3_sideboard" : "post_draft",
  );
  const [isCommanderCube, setIsCommanderCube] = useState(false);
  const [secondsLeft, setSecondsLeft] = useState(mode === "bo3_sideboard" ? 108 : 554);

  const [mainboard, setMainboard] = useState<EventCard[]>(() => [...DEMO_LIMITED_MAINBOARD]);
  const [sideboard, setSideboard] = useState<EventCard[]>(() => [...DEMO_LIMITED_SIDEBOARD]);
  const [basics, setBasics] = useState<Record<"W" | "U" | "B" | "R" | "G", number>>({
    W: 0,
    U: 0,
    B: 9,
    R: 0,
    G: 8,
  });
  const [selectedCard, setSelectedCard] = useState<EventCard | null>(
    DEMO_LIMITED_MAINBOARD[0] ?? null,
  );
  const [sideboardFilter, setSideboardFilter] = useState<LimitedColor | "ALL">("ALL");

  useEffect(() => {
    if (isDemo) return;
    const timer = window.setInterval(() => {
      setSecondsLeft((prev) => (prev > 0 ? prev - 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [isDemo]);

  const totalBasics = basics.W + basics.U + basics.B + basics.R + basics.G;
  const totalMainboard = mainboard.length + totalBasics;
  const minDeckSize = isCommanderCube ? 60 : 40;
  const isLegalCount = totalMainboard >= minDeckSize;

  const commanderCandidate = useMemo(
    () => mainboard.find((c) => c.isLegendaryCreature) ?? null,
    [mainboard],
  );

  const curveCounts = useMemo(() => {
    const counts = [0, 0, 0, 0, 0, 0]; // 1, 2, 3, 4, 5, 6+
    for (const card of mainboard) {
      if (card.color === "L" || card.typeLine.includes("Land")) continue;
      const idx = Math.max(0, Math.min(5, Math.max(1, card.manaValue) - 1));
      counts[idx] = (counts[idx] ?? 0) + 1;
    }
    return counts;
  }, [mainboard]);
  const maxCurve = Math.max(1, ...curveCounts);

  const creatures = useMemo(
    () => groupByName(mainboard.filter((c) => c.typeLine.includes("Creature"))),
    [mainboard],
  );
  const spells = useMemo(
    () =>
      groupByName(
        mainboard.filter(
          (c) => !c.typeLine.includes("Creature") && !c.typeLine.includes("Land"),
        ),
      ),
    [mainboard],
  );
  const nonbasicLands = useMemo(
    () => groupByName(mainboard.filter((c) => c.typeLine.includes("Land"))),
    [mainboard],
  );

  const filteredSideboard = useMemo(() => {
    const base =
      sideboardFilter === "ALL"
        ? sideboard
        : sideboard.filter((c) => c.color === sideboardFilter);
    return groupByName(base);
  }, [sideboard, sideboardFilter]);

  const moveToSideboard = (id: string): void => {
    const target = mainboard.find((c) => c.id === id);
    if (!target) return;
    setMainboard((prev) => prev.filter((c) => c.id !== id));
    setSideboard((prev) => [target, ...prev]);
    setSelectedCard(target);
  };

  const moveToMainboard = (id: string): void => {
    const target = sideboard.find((c) => c.id === id);
    if (!target) return;
    setSideboard((prev) => prev.filter((c) => c.id !== id));
    setMainboard((prev) => [target, ...prev]);
    setSelectedCard(target);
  };

  const adjustBasic = (symbol: "W" | "U" | "B" | "R" | "G", delta: number): void => {
    setBasics((prev) => ({
      ...prev,
      [symbol]: Math.max(0, Math.min(30, prev[symbol] + delta)),
    }));
  };

  const handleSubmit = (): void => {
    if (!isLegalCount) {
      toast.error(`Add at least ${minDeckSize - totalMainboard} more card(s) to reach ${minDeckSize}.`);
      return;
    }
    if (mode === "bo3_sideboard") {
      toast.success("Sideboard locked — entering Game 2");
    } else {
      toast.success("Deck submitted — opening Tournament Hub");
      void navigate(`/events/${eventId ?? "demo-event"}/hub${isDemo ? "?preview=demo" : ""}`);
    }
  };

  return (
    <section className={s.fullPage} aria-label="Limited Deckbuilding and Sideboarding">
      {/* Header Bar */}
      <header className={s.topBar}>
        <div className={s.topLeft}>
          <ActionButton
            treatment="compact-form"
            icon={<ChevronLeft />}
            onClick={() =>
              void navigate(
                `/events/${eventId ?? "demo-event"}/${mode === "bo3_sideboard" ? "hub" : "draft"}${isDemo ? "?preview=demo" : ""}`,
              )
            }
          >
            {mode === "bo3_sideboard" ? "Hub" : "Draft"}
          </ActionButton>
          <div>
            <h1 className={s.pageTitle}>
              {mode === "bo3_sideboard"
                ? "BO3 Sideboarding · Round 2 vs Morgan"
                : "Friday Night Bloomburrow Keeper Draft"}
            </h1>
            <p className={s.pageSub}>
              {mode === "bo3_sideboard"
                ? "Game 1 Won · Sideboarding for Game 2 · Click any card to swap"
                : isCommanderCube
                  ? "Commander Cube · 60-card minimum · Unlimited basic lands"
                  : "Post-Draft Deckbuilding · Auto-submits at 00:00"}
            </p>
          </div>
          {mode === "bo3_sideboard" && (
            <span className={s.bronzeBadge} data-tone="ready">
              Game 1 Won (1–0)
            </span>
          )}
        </div>

        <div className={s.topRight}>
          {isDemo && (
            <div className={s.pillGroup} role="group" aria-label="Deckbuild mode">
              <button
                type="button"
                className={s.pill}
                aria-pressed={mode === "post_draft"}
                onClick={() => {
                  setMode("post_draft");
                  setSecondsLeft(554);
                }}
              >
                Post-Draft (10m)
              </button>
              <button
                type="button"
                className={s.pill}
                aria-pressed={mode === "bo3_sideboard"}
                onClick={() => {
                  setMode("bo3_sideboard");
                  setSecondsLeft(108);
                }}
              >
                BO3 Sideboard (2m)
              </button>
              <button
                type="button"
                className={s.pill}
                aria-pressed={isCommanderCube}
                onClick={() => setIsCommanderCube((v) => !v)}
              >
                {isCommanderCube ? "Commander (60)" : "Limited (40)"}
              </button>
            </div>
          )}

          <span
            className={s.bronzeBadge}
            data-tone={isLegalCount ? "ready" : "warn"}
          >
            {totalMainboard} / {minDeckSize} min
          </span>

          <span
            className={s.timerChip}
            data-urgent={secondsLeft <= 30 ? "true" : undefined}
          >
            {formatClock(secondsLeft)}{" "}
            {mode === "bo3_sideboard" ? "sideboard" : "deckbuild"}
          </span>

          <ActionButton
            treatment="compact-form"
            emphasis="primary"
            icon={<Check />}
            disabled={!isLegalCount}
            onClick={handleSubmit}
          >
            {mode === "bo3_sideboard" ? "Ready for Game 2" : "Submit Deck"}
          </ActionButton>
        </div>
      </header>

      {/* 3-Pane Workbench */}
      <div className={s.deckWorkbench}>
        {/* Left Pane: Card Inspector + Basic Lands Quick-Adder + Mana Curve */}
        <aside className={s.pane} aria-label="Card inspector, basic lands, and mana curve">
          <div className={s.paneHead}>
            <h2 className={s.paneTitle}>Lands & Curve</h2>
            <span className={s.bronzeBadge}>
              {totalBasics + nonbasicLands.reduce((acc, g) => acc + g.ids.length, 0)} Lands
            </span>
          </div>

          <div className={s.paneScroll} style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
            {/* Mana Curve */}
            <div>
              <div className={s.groupHeading} style={{ marginTop: 0, borderBottom: 0 }}>
                <span>Mana Curve</span>
                <span>{mainboard.filter((c) => !c.typeLine.includes("Land")).length} Spells</span>
              </div>
              <div className={s.curveBars} aria-label="Mana curve">
                {curveCounts.map((count, idx) => (
                  <div key={idx} className={s.curveCol}>
                    <span className={s.curveLabel}>{count}</span>
                    <div
                      className={s.curveBar}
                      style={{ height: `${Math.max(8, Math.round((count / maxCurve) * 42))}px` }}
                    />
                    <span className={s.curveLabel}>{idx === 5 ? "6+" : idx + 1}</span>
                  </div>
                ))}
              </div>
            </div>

            {/* Unlimited Basic Lands Quick-Adder */}
            <div>
              <div className={s.groupHeading} style={{ borderBottom: 0 }}>
                <span>Basic Lands</span>
                <span>Unlimited</span>
              </div>
              <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                {BASIC_LANDS.map((land) => (
                  <div key={land.id} className={s.basicLandRow}>
                    <img
                      src={manaSymbolUrl(land.symbol)}
                      alt={land.symbol}
                      style={{ width: "16px", height: "16px" }}
                    />
                    <span className={s.deckRowName}>{land.name}</span>
                    <div className={s.stepper}>
                      <button
                        type="button"
                        className={s.stepBtn}
                        aria-label={`Remove ${land.name}`}
                        onClick={() => adjustBasic(land.symbol, -1)}
                      >
                        −
                      </button>
                      <span className={s.bronzeBadge} style={{ minWidth: "30px" }}>
                        ×{basics[land.symbol]}
                      </span>
                      <button
                        type="button"
                        className={s.stepBtn}
                        aria-label={`Add ${land.name}`}
                        onClick={() => adjustBasic(land.symbol, 1)}
                      >
                        +
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            </div>

            {/* Compact Card Inspector */}
            {selectedCard && (
              <div
                style={{
                  marginTop: "auto",
                  padding: "10px 12px",
                  borderRadius: "10px",
                  border: "1px solid rgba(215, 183, 124, 0.24)",
                  background: "rgba(10, 13, 19, 0.68)",
                  display: "flex",
                  flexDirection: "column",
                  gap: "6px",
                }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "8px" }}>
                  <span className={s.deckRowName} style={{ fontSize: "15px" }}>
                    {selectedCard.name}
                  </span>
                  <ManaCost cost={selectedCard.cost} />
                </div>
                <span className={s.pageSub} style={{ margin: 0 }}>
                  {selectedCard.typeLine}
                  {selectedCard.powerToughness ? ` · ${selectedCard.powerToughness}` : ""}
                </span>
                <p
                  style={{
                    margin: 0,
                    fontSize: "12px",
                    lineHeight: 1.45,
                    color: "rgba(238, 231, 219, 0.82)",
                  }}
                >
                  {selectedCard.oracleText}
                </p>
              </div>
            )}
          </div>
        </aside>

        {/* Center Pane: Mainboard */}
        <section className={s.pane} aria-label="Mainboard">
          <div className={s.paneHead}>
            <h2 className={s.paneTitle}>
              Mainboard
              <span className={s.obsidianBadge}>×{totalMainboard}</span>
            </h2>
            <span className={s.pageSub} style={{ margin: 0 }}>
              Click row to move to Sideboard
            </span>
          </div>

          <div className={s.paneScroll}>
            {isCommanderCube && (
              <div
                style={{
                  padding: "9px 12px",
                  marginBottom: "8px",
                  borderRadius: "8px",
                  border: "1px solid rgba(215, 183, 124, 0.42)",
                  background: "rgba(65, 48, 29, 0.30)",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: "8px",
                }}
              >
                <div>
                  <span className={s.pageSub} style={{ margin: 0, display: "block" }}>
                    Commander Slot
                  </span>
                  <span className={s.deckRowName}>
                    {commanderCandidate?.name ?? "Select a Legendary Creature"}
                  </span>
                </div>
                {commanderCandidate && <ManaCost cost={commanderCandidate.cost} />}
              </div>
            )}

            <div className={s.groupHeading} style={{ marginTop: 0 }}>
              <span>Creatures</span>
              <span>{creatures.reduce((sum, g) => sum + g.ids.length, 0)}</span>
            </div>
            {creatures.map((group) => (
              <button
                key={group.name}
                type="button"
                className={s.deckRow}
                data-selected={selectedCard?.name === group.name ? "true" : undefined}
                onMouseEnter={() => setSelectedCard(group.sample)}
                onClick={() => moveToSideboard(group.ids[0]!)}
              >
                <span className={s.bronzeBadge}>×{group.ids.length}</span>
                <span className={s.deckRowName}>{group.name}</span>
                <ManaCost cost={group.sample.cost} />
                <ArrowLeftRight size={12} style={{ opacity: 0.45 }} aria-hidden="true" />
              </button>
            ))}

            <div className={s.groupHeading}>
              <span>Spells & Permanents</span>
              <span>{spells.reduce((sum, g) => sum + g.ids.length, 0)}</span>
            </div>
            {spells.map((group) => (
              <button
                key={group.name}
                type="button"
                className={s.deckRow}
                data-selected={selectedCard?.name === group.name ? "true" : undefined}
                onMouseEnter={() => setSelectedCard(group.sample)}
                onClick={() => moveToSideboard(group.ids[0]!)}
              >
                <span className={s.bronzeBadge}>×{group.ids.length}</span>
                <span className={s.deckRowName}>{group.name}</span>
                <ManaCost cost={group.sample.cost} />
                <ArrowLeftRight size={12} style={{ opacity: 0.45 }} aria-hidden="true" />
              </button>
            ))}

            <div className={s.groupHeading}>
              <span>Lands</span>
              <span>{totalBasics + nonbasicLands.reduce((sum, g) => sum + g.ids.length, 0)}</span>
            </div>
            {nonbasicLands.map((group) => (
              <button
                key={group.name}
                type="button"
                className={s.deckRow}
                data-selected={selectedCard?.name === group.name ? "true" : undefined}
                onMouseEnter={() => setSelectedCard(group.sample)}
                onClick={() => moveToSideboard(group.ids[0]!)}
              >
                <span className={s.bronzeBadge}>×{group.ids.length}</span>
                <span className={s.deckRowName}>{group.name}</span>
                <span className={s.pageSub} style={{ margin: 0 }}>Nonbasic</span>
                <ArrowLeftRight size={12} style={{ opacity: 0.45 }} aria-hidden="true" />
              </button>
            ))}
            {BASIC_LANDS.filter((l) => basics[l.symbol] > 0).map((land) => (
              <button
                key={land.id}
                type="button"
                className={s.deckRow}
                onClick={() => adjustBasic(land.symbol, -1)}
              >
                <span className={s.bronzeBadge}>×{basics[land.symbol]}</span>
                <span className={s.deckRowName}>{land.name}</span>
                <ManaCost cost={[land.symbol]} />
                <span className={s.pageSub} style={{ margin: 0 }}>Basic</span>
              </button>
            ))}
          </div>
        </section>

        {/* Right Pane: Pool / Sideboard */}
        <section className={s.pane} aria-label="Sideboard and drafted pool">
          <div className={s.paneHead}>
            <h2 className={s.paneTitle}>
              {mode === "bo3_sideboard" ? "Sideboard" : "Drafted Pool"}
              <span className={s.obsidianBadge}>×{sideboard.length}</span>
            </h2>
            <div className={s.pillGroup} role="group" aria-label="Filter sideboard by color">
              {(["ALL", "W", "U", "B", "R", "G"] as const).map((col) => (
                <button
                  key={col}
                  type="button"
                  className={s.pill}
                  style={{ height: "24px", padding: "0 7px", fontSize: "11px" }}
                  aria-pressed={sideboardFilter === col}
                  onClick={() => setSideboardFilter(col)}
                >
                  {col === "ALL" ? "All" : col}
                </button>
              ))}
            </div>
          </div>

          <div className={s.paneScroll}>
            {filteredSideboard.length === 0 ? (
              <p className={s.pageSub}>No cards in this filter.</p>
            ) : (
              filteredSideboard.map((group) => (
                <button
                  key={group.name}
                  type="button"
                  className={s.deckRow}
                  data-selected={selectedCard?.name === group.name ? "true" : undefined}
                  onMouseEnter={() => setSelectedCard(group.sample)}
                  onClick={() => moveToMainboard(group.ids[0]!)}
                >
                  <span className={s.bronzeBadge}>×{group.ids.length}</span>
                  <span className={s.deckRowName}>{group.name}</span>
                  <ManaCost cost={group.sample.cost} />
                  <ArrowLeftRight size={12} style={{ opacity: 0.45 }} aria-hidden="true" />
                </button>
              ))
            )}
          </div>
        </section>
      </div>
    </section>
  );
}
