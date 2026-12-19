import {
  isClosedView,
  TradeClosedSpecimen,
  tradeClosedUses,
} from "./TradeClosedSpecimen";
import type { TradeClosure } from "@spellwake/ui";
import {
  lazy,
  Suspense,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { ArrowUpRight, Layers2 } from "lucide-react";
import { DeckControls, ImportControls, PredictionControls } from "./specimens";
import {
  locationView,
  originalUrl,
  references,
  surfaces,
  views,
  type View,
} from "./references";
import {
  TablePreferences,
  PictureZoom,
  BadgeChoice,
  preferenceUses,
} from "./PreferenceSpecimens";
import { FilterSpecimen, filterUses } from "./FilterSpecimens";
import { AmountSpecimen, amountUses } from "./AmountSpecimens";
import {
  FeedbackSpecimen,
  feedbackUses,
} from "./FeedbackSpecimens";
import { NavigationSpecimen, navigationUses } from "./NavigationSpecimens";
import { popupUses } from "./popupExamples";
import { RankSpecimen, rankUses } from "./RankSpecimens";
import { UsageMap, type ControlUse } from "./UsageMap";
import {
  ConfirmationSpecimen,
  ConfirmationExample,
  confirmationUses,
  isConfirmationView,
} from "./ConfirmationSpecimen";
import { AccountEntrySpecimen, accountEntryUses } from "./AccountEntrySpecimen";
import { CastingCostSpecimen, castingCostUses } from "./CastingCostSpecimen";
import "./gallery.css";
import "./combat-preview.css";

const PopupSpecimen = lazy(() => import("./PopupSpecimens"));
const ModeSpecimen = lazy(() => import("./ModeSpecimens"));
const StackSpecimen = lazy(() => import("./StackSpecimens"));

const stackUses: ControlUse[] = [
  {
    id: "spell-stack",
    name: "Compact spell stack",
    approvedCount: 25,
    description:
      "Overlapping spells and abilities, older-item inspection, quiet waiting and an empty or remaining pile.",
    screens: [
      "AS01:stack",
      "AS03:stack",
      "AS05:stack",
      "AS06:stack",
      "AS07:stack",
      "AS07:long-trigger",
      "AS08:stack",
    ],
  },
];
const modeUses: ControlUse[] = [
  {
    id: "card-face",
    name: "Original card face",
    description:
      "Full original image for showing the spell during targeting.",
    approvedCount: 62,
    screens: ["MC04:face", "MC05:face", "MM06:face"],
  },
];

function App() {
  const [view, setView] = useState(locationView);
  const focusAfterNavigation = useRef<string | undefined>(undefined);
  useEffect(() => {
    const target = focusAfterNavigation.current;
    if (target) document.getElementById(target)?.focus();
    focusAfterNavigation.current = undefined;
  }, [view]);
  useEffect(() => {
    const onPop = () => setView(locationView());
    window.addEventListener("popstate", onPop);
    return () => window.removeEventListener("popstate", onPop);
  }, []);
  function navigate(
    next: View,
    focusId?: string,
    example?: {
      completedTrade?: boolean;
      closure?: TradeClosure;
      replace?: boolean;
    },
  ) {
    if (next === view) return;
    focusAfterNavigation.current = focusId;
    const url = new URL(window.location.href);
    url.searchParams.set("view", next);
    const { replace, ...entry } = example ?? {};
    if (replace) window.history.replaceState({ from: view, ...entry }, "", url);
    else window.history.pushState({ from: view, ...entry }, "", url);
    setView(next);
  }
  const closed = isClosedView(view);
  const ref = references[view];
  const preferences = [
    "Table settings",
    "Picture zoom",
    "Badge choice",
  ].includes(ref.surface);
  const filters = [
    "Collection filters",
    "Listing filters",
    "Supply vote",
  ].includes(ref.surface);
  const amounts = ref.surface === "Amounts";
  const feedback = ref.surface === "Messages";
  const navigation = ref.surface === "Navigation";
  const popups = ref.surface === "Menus and tooltips";
  const ranks = ref.surface === "Ranks and loading";
  const printedModes = ref.surface === "Printed card modes";
  const stack = ref.surface === "Spell stack";
  const castingCost = ref.surface === "Casting costs";
  const accountEntry = ref.surface === "Account entry";
  const confirmations = isConfirmationView(view);
  const wideComparison =
    closed ||
    confirmations ||
    accountEntry ||
    castingCost ||
    printedModes ||
    stack;
  const nativeScale = popups || ranks || wideComparison;
  const uses = closed
    ? tradeClosedUses
    : confirmations
      ? confirmationUses
      : accountEntry
        ? accountEntryUses
        : castingCost
          ? castingCostUses
          : stack
            ? stackUses
            : printedModes
              ? modeUses
              : ranks
                ? rankUses
                : popups
                  ? popupUses
                  : navigation
                    ? navigationUses
                    : feedback
                      ? feedbackUses
                      : amounts
                        ? amountUses
                        : filters
                          ? filterUses
                          : preferences
                            ? preferenceUses
                            : undefined;
  const fullStrip =
    navigation && view.startsWith("ST-") && view.endsWith(":tabs");
  const original = originalUrl(view);
  const [width, height] = ref.size;
  return (
    <>
      <header className="top">
        <div className="shell mast">
          <a href="../index.html" className="brand">
            Spellwake
          </a>
          <span className="rule" />
          <span>Design system</span>
          <a href="../breakdown.html#shared">
            Component map <ArrowUpRight size={15} />
          </a>
        </div>
      </header>
      <main className="shell">
        <div className="intro">
          <h1>Shared controls</h1>
          <p>
            {closed
              ? view === "TR10:unavailable"
                ? "The reference shows the unavailable title. The live notice includes the shared Back action."
                : "Confirm Cancel trade in an open room to reach this notice. Back returns to the conversation."
              : confirmations
                ? "Try either action inside the dialog. Each example runs locally and can be reopened."
                : accountEntry
                  ? "Try a provider or enter the six-digit example code. Each comparison uses the approved screen’s pixel dimensions."
                  : castingCost
                    ? "Compare the payment controls."
                    : stack
                      ? "Click a card to inspect it. Use the arrow keys or scroll over the pile to read older items. Escape closes inspection."
                      : printedModes
                        ? "Full original card face highlights at native size."
                        : ranks
                          ? "Compare season ranks, compact rank emblems and loading placeholders at native size."
                          : popups
                            ? "Open a menu or focus a hint to compare it with the approved screen at native size."
                            : navigation
                              ? "Section links and peer tabs in the approved Market and League screens."
                              : feedback
                                ? "Empty states across the approved screens."
                                : amounts
                                  ? "Quantity controls and coin amounts across the approved screens."
                                  : filters
                                    ? "Checkboxes and removable filter chips across Collection, Listings, and Supply."
                                    : preferences
                                      ? "Range slider, setting switch, and radio group in approved desktop settings."
                                      : "Action button, text field, and select menu in approved desktop screens."}
          </p>
        </div>
        <nav aria-label="Preview screen" className="tabs">
          {surfaces.map((surface) => (
            <button
              type="button"
              key={surface}
              aria-current={ref.surface === surface ? "page" : undefined}
              onClick={() => {
                const next = views.find(
                  (id) => references[id].surface === surface,
                );
                if (next) navigate(next);
              }}
            >
              {surface}
            </button>
          ))}
        </nav>
        <div
          onScrollCapture={
            wideComparison
              ? (event) => {
                  const source = event.target;
                  if (!(source instanceof HTMLElement)) return;
                  const peer = source.matches(".popup-stage")
                    ? ".reference-inner"
                    : source.matches(".reference-inner")
                      ? ".popup-stage"
                      : null;
                  const pane = peer
                    ? event.currentTarget.querySelector<HTMLElement>(peer)
                    : null;
                  if (pane && Math.abs(pane.scrollLeft - source.scrollLeft) > 1)
                    pane.scrollLeft = source.scrollLeft;
                }
              : undefined
          }
          style={
            nativeScale
              ? ({ "--sample-height": ref.crop[3] + "px" } as CSSProperties)
              : undefined
          }
          className={
            nativeScale
              ? "preference-comparison popup-comparison" +
                (wideComparison ? " mode-comparison" : "") +
                (stack ? " stack-comparison" : "")
              : uses
                ? fullStrip
                  ? "preference-comparison navigation-wide"
                  : "preference-comparison"
                : "original-comparison"
          }
        >
          <section className="live" aria-labelledby="live-heading">
            <div className="section-head">
              <h2 id="live-heading">
                <span className="live-dot" />
                Live controls
              </h2>
              <label className="preset">
                <span id="preview-state-label">State</span>
                <select
                  aria-labelledby="preview-state-label"
                  value={view}
                  onChange={(event) =>
                    navigate(event.currentTarget.value as View)
                  }
                >
                  {views
                    .filter((id) => references[id].surface === ref.surface)
                    .map((id) => (
                      <option key={id} value={id}>
                        {references[id].state}
                      </option>
                    ))}
                </select>
              </label>
            </div>
            {closed ? (
              <TradeClosedSpecimen
                key={view}
                view={view}
                onBack={() => navigate("DL-01")}
              />
            ) : confirmations ? (
              <ConfirmationSpecimen view={view} />
            ) : accountEntry ? (
              <AccountEntrySpecimen key={view} view={view} />
            ) : castingCost ? (
              <CastingCostSpecimen key={view} view={view} />
            ) : stack ? (
              <Suspense
                fallback={<div className="popup-stage" aria-busy="true" />}
              >
                <StackSpecimen key={view} view={view} />
              </Suspense>
            ) : printedModes ? (
              <Suspense
                fallback={<div className="popup-stage" aria-busy="true" />}
              >
                <ModeSpecimen key={view} view={view} />
              </Suspense>
            ) : ranks ? (
              <RankSpecimen view={view} />
            ) : popups ? (
              <Suspense
                fallback={<div className="popup-stage" aria-busy="true" />}
              >
                <PopupSpecimen key={view} view={view} />
              </Suspense>
            ) : navigation ? (
              <NavigationSpecimen view={view} navigate={navigate} />
            ) : feedback ? (
              <FeedbackSpecimen
                key={view}
                view={view}
                clearFilters={() => navigate("DL-01", "deck-search")}
              />
            ) : amounts ? (
              <AmountSpecimen key={view} view={view} />
            ) : filters ? (
              <FilterSpecimen key={view} view={view} />
            ) : ref.surface === "Deck library" ? (
              <DeckControls
                key={view}
                view={view}
                navigate={(next) => navigate(next, "deck-link")}
              />
            ) : ref.surface === "Predictions" ? (
              <PredictionControls />
            ) : ref.surface === "Table settings" ? (
              <TablePreferences key={view} view={view} />
            ) : ref.surface === "Picture zoom" ? (
              <PictureZoom />
            ) : ref.surface === "Badge choice" ? (
              <BadgeChoice />
            ) : (
              <ImportControls
                key={view}
                view={view}
                cancel={() => navigate("DL-01", "open-deck-import")}
              />
            )}
          </section>
          <section className="reference" aria-labelledby="ref-heading">
            <div className="section-head">
              <h2 id="ref-heading">
                <Layers2 size={17} />
                {view === "AS07:long-trigger"
                  ? "Stack layout reference"
                  : "Approved reference"}{" "}
                <small>{view.split(":")[0]}</small>
              </h2>
              <a href={original} target="_blank" rel="noreferrer">
                Full screen <ArrowUpRight size={15} />
              </a>
            </div>
            <div className="reference-inner">
              <svg
                role="img"
                aria-label={
                  view === "AS07:long-trigger"
                    ? "Approved stack layout with Soul Warden"
                    : ref.surface + ", " + ref.state + ", approved controls"
                }
                viewBox={ref.crop.join(" ")}
                style={
                  nativeScale
                    ? { width: ref.crop[2], height: ref.crop[3], flexShrink: 0 }
                    : { maxWidth: ref.crop[2] }
                }
              >
                <image href={original} width={width} height={height} />
              </svg>
            </div>
            <details key={view}>
              <summary>Show full composition</summary>
              <img
                loading="lazy"
                src={original}
                alt={ref.surface + " approved desktop composition"}
              />
            </details>
          </section>
        </div>
        {uses && <UsageMap uses={uses} />}
      </main>
    </>
  );
}
export default function GalleryApp() {
  const query = new URLSearchParams(location.search);
  const confirmation = query.get("confirmation");
  if (isConfirmationView(confirmation)) {
    return <ConfirmationExample view={confirmation} />;
  }
  return <App />;
}
