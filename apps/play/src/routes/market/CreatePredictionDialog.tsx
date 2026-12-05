import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
  type RefObject,
} from "react";
import {
  CalendarDays,
  ChevronLeft,
  ChevronRight,
} from "@spellwake/ui/icons";
import { Dialog, EmptyState, TextField } from "@spellwake/ui";
import { SetBadge } from "../../components/SetBadge";
import { visibleFinishLabel } from "../../cosmetics/card-foils";
import { useScryfallSets } from "../../data/scryfall-sets";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import type { ListingItem } from "../../market/listing-sources";
import {
  addDays,
  canonicalTarget,
  dateProblem,
  longDay,
  scheduleFrom,
  shortDay,
  targetProblem,
  usd,
  utcDay,
  type Condition,
  type PrintingLabel,
  type ReadyPredictions,
  type Schedule,
} from "../../market/prediction-sources";
import { formatDisplayTreatment, SplitShowcase } from "./ListingDialogs";
import * as m from "./market.css";
import * as s from "./predictions.css";

const CONDITIONS: readonly { value: Condition; label: string }[] = [
  { value: "reached_by", label: "Reaches by date" },
  { value: "at_deadline", label: "At least on date" },
];
const WEEKDAYS = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
const MONTH_NAMES = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];
const monthOf = (ymd: string) => ymd.slice(0, 7);
const shiftMonth = (month: string, by: number) => {
  const [year, index] = month.split("-").map(Number);
  const date = new Date(Date.UTC(year!, index! - 1 + by, 1));
  return utcDay(date).slice(0, 7);
};

function toShowcaseCard(card: PrintingLabel): ListingItem {
  return {
    kind: "card",
    cardId: card.printingId,
    name: card.name,
    setCode: card.setCode,
    setName: card.setName ?? card.setCode ?? "",
    number: card.collectorNumber ?? null,
    finish: card.finish,
    ...(card.promoTypes ? { promoTypes: card.promoTypes } : {}),
    rarity: null,
    faceUrl: card.faceUrl,
    artUrl: null,
    type: null,
    rules: null,
    manaValue: null,
    colors: null,
    identity: null,
    legality: null,
  };
}

/** A month of dates; arrows move the focused day, Enter chooses it, Escape closes. */
function Calendar({
  value,
  schedule,
  onChoose,
  onClose,
}: {
  value: string | null;
  schedule: Schedule;
  onChoose: (ymd: string) => void;
  onClose: () => void;
}): ReactElement {
  const [focused, setFocused] = useState(value ?? schedule.earliest);
  const [month, setMonth] = useState(monthOf(focused));
  const grid = useRef<HTMLDivElement>(null);
  useEffect(() => {
    grid.current
      ?.querySelector<HTMLButtonElement>(`[data-day="${focused}"]`)
      ?.focus();
  }, [focused]);
  const first = `${month}-01`;
  // Monday-first offset of the month's first day.
  const offset = (new Date(`${first}T00:00:00Z`).getUTCDay() + 6) % 7;
  const length = new Date(
    Date.UTC(Number(month.slice(0, 4)), Number(month.slice(5, 7)), 0),
  ).getUTCDate();
  const usable = (ymd: string) =>
    ymd >= schedule.earliest && ymd <= schedule.latest;
  const move = (days: number) => {
    const next = addDays(focused, days);
    setFocused(next);
    setMonth(monthOf(next));
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const steps: Record<string, number> = {
      ArrowLeft: -1,
      ArrowRight: 1,
      ArrowUp: -7,
      ArrowDown: 7,
    };
    if (event.key in steps) {
      event.preventDefault();
      move(steps[event.key]!);
    } else if (event.key === "PageUp" || event.key === "PageDown") {
      event.preventDefault();
      const next = `${shiftMonth(monthOf(focused), event.key === "PageUp" ? -1 : 1)}-${focused.slice(8)}`;
      const valid = new Date(`${next}T00:00:00Z`).toISOString().slice(0, 10);
      setFocused(valid);
      setMonth(monthOf(valid));
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  };
  const [year, index] = month.split("-").map(Number);
  return (
    <div
      className={s.createCalendar}
      role="dialog"
      aria-label="Choose end date"
      onKeyDown={onKeyDown}
    >
      <div className={s.createCalendarHead}>
        <button
          type="button"
          className={s.createMonthBtn}
          aria-label="Previous month"
          disabled={month <= monthOf(schedule.earliest)}
          onClick={() => setMonth(shiftMonth(month, -1))}
        >
          <ChevronLeft aria-hidden="true" />
        </button>
        <span aria-live="polite">
          {MONTH_NAMES[index! - 1]} {year}
        </span>
        <button
          type="button"
          className={s.createMonthBtn}
          aria-label="Next month"
          disabled={month >= monthOf(schedule.latest)}
          onClick={() => setMonth(shiftMonth(month, 1))}
        >
          <ChevronRight aria-hidden="true" />
        </button>
      </div>
      <div className={s.createWeekdays} aria-hidden="true">
        {WEEKDAYS.map((day) => (
          <span key={day}>{day}</span>
        ))}
      </div>
      <div className={s.createDays} role="grid" ref={grid}>
        {Array.from({ length: offset }, (_, at) => (
          <span key={`gap-${at}`} />
        ))}
        {Array.from({ length }, (_, at) => {
          const ymd = `${month}-${String(at + 1).padStart(2, "0")}`;
          return (
            <button
              key={ymd}
              type="button"
              className={s.createDay}
              data-day={ymd}
              role="gridcell"
              aria-selected={ymd === value}
              aria-label={longDay(ymd)}
              tabIndex={ymd === focused ? 0 : -1}
              disabled={!usable(ymd)}
              onClick={() => onChoose(ymd)}
            >
              {at + 1}
            </button>
          );
        })}
      </div>
    </div>
  );
}

/**
 * Create prediction modal — Split Card Showcase mirroring CreateListingDialog
 * and BuyOrderDialog 1-to-1 (Two-Tone Split Stage, interactive SplitShowcase
 * chamber, dark-glass controls, and warm-ivory pill CTA).
 */
export function CreatePredictionDialog({
  open,
  source,
  onClose,
  returnFocusRef,
}: {
  open: boolean;
  source: ReadyPredictions;
  onClose: () => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}): ReactElement {
  const targetId = useId();
  const [stage, setStage] = useState<"pick" | "terms">("pick");
  const [query, setQuery] = useState("");
  const [pick, setPick] = useState<PrintingLabel | null>(null);
  const [card, setCard] = useState<PrintingLabel | null>(null);
  const [target, setTarget] = useState("");
  const [deadline, setDeadline] = useState<string | null>(null);
  const [condition, setCondition] = useState<Condition>("reached_by");
  const [touched, setTouched] = useState({ target: false, date: false });
  const [isCalendarOpen, setIsCalendarOpen] = useState(false);
  const [openedAt, setOpenedAt] = useState(() => new Date());
  const dateButton = useRef<HTMLButtonElement>(null);
  const pickerListRef = useRef<HTMLDivElement>(null);

  useScrollTopOnChange(pickerListRef, query);

  // Each opening starts a fresh draft.
  useEffect(() => {
    if (!open) return;
    setStage("pick");
    setQuery("");
    setPick(null);
    setCard(null);
    setTarget("");
    setDeadline(null);
    setCondition("reached_by");
    setTouched({ target: false, date: false });
    setIsCalendarOpen(false);
    setOpenedAt(new Date());
  }, [open]);

  const { searchCards, checkPrice } = source;
  useEffect(() => {
    if (!open || stage !== "pick") {
      searchCards(null);
      return;
    }
    searchCards(query);
  }, [open, stage, query, searchCards]);

  useEffect(() => () => searchCards(null), [searchCards]);

  useEffect(() => {
    checkPrice(open && stage === "terms" ? (card?.printingId ?? null) : null);
  }, [open, stage, card?.printingId, checkPrice]);

  const schedule = useMemo(() => scheduleFrom(openedAt), [openedAt]);
  const price =
    card && source.price?.printingId === card.printingId ? source.price : null;
  const targetError = targetProblem(target);
  const dateError = dateProblem(deadline, schedule);
  const canCreate =
    !!card &&
    price?.state === "ready" &&
    targetError === null &&
    dateError === null &&
    !source.publishPending;

  const enterTerms = (chosen: PrintingLabel) => {
    setPick(chosen);
    setCard(chosen);
    setStage("terms");
  };

  const liveQuestion = useMemo(() => {
    if (!card) return "Create prediction";
    const pricePart =
      targetError === null ? usd(canonicalTarget(target)) : "$—";
    const datePart = deadline ? shortDay(deadline) : "…";
    return condition === "reached_by"
      ? `Will ${card.name} reach ${pricePart} by ${datePart}?`
      : `Will ${card.name} be at least ${pricePart} on ${datePart}?`;
  }, [card, target, targetError, deadline, condition]);

  const activeError =
    price?.state === "unavailable"
      ? "Price unavailable for this printing."
      : price?.state === "failed"
        ? "Couldn’t check the price for this printing."
        : touched.target && targetError
          ? targetError
          : touched.date && dateError
            ? dateError
            : source.commandFailure;

  const { cards } = source;
  const scryfallSets = useScryfallSets();
  const setNameByCode = useMemo(
    () =>
      new Map(
        scryfallSets.map((entry) => [entry.code.toLowerCase(), entry.name]),
      ),
    [scryfallSets],
  );
  const setNameOf = (setCode: string | null | undefined): string | null => {
    if (!setCode) return null;
    return setNameByCode.get(setCode.toLowerCase()) ?? null;
  };
  const activePick = useMemo(() => {
    if (pick && cards.items.some((item) => item.printingId === pick.printingId)) {
      return pick;
    }
    return cards.items[0] ?? pick;
  }, [pick, cards.items]);

  return (
    <Dialog
      open={open}
      title="Create prediction"
      chrome="bare"
      className={stage === "pick" ? m.splitDialogWide : m.splitDialog}
      busy={source.publishPending}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (!source.publishPending) onClose();
      }}
    >
      {stage === "pick" ? (
        <div className={m.splitStageGrid}>
          <SplitShowcase item={activePick ? toShowcaseCard(activePick) : null} />

          <div className={m.splitControls}>
            <div className={m.splitHeader}>
              <h3 className={m.splitTitle}>Select card</h3>
            </div>

            <div className={m.modalPickerSearch}>
              <TextField
                type="search"
                label="Search cards"
                placeholder="Search cards…"
                hideLabel
                treatment="compact-form"
                value={query}
                onValueChange={setQuery}
                data-autofocus=""
              />
            </div>

            <div
              ref={pickerListRef}
              className={m.splitPickerList}
              role="listbox"
              aria-label="Cards"
              onScroll={(event) => {
                const node = event.currentTarget;
                if (
                  node.scrollHeight - node.scrollTop - node.clientHeight <
                  120
                ) {
                  cards.loadMore();
                }
              }}
            >
              {cards.state === "loading" ? (
                <div className={m.myMarketEmpty}>
                  <EmptyState title="Searching cards…" />
                </div>
              ) : cards.items.length > 0 ? (
                <>
                  {cards.items.map((item) => {
                    const selected = activePick?.printingId === item.printingId;
                    const treatment = formatDisplayTreatment(item.finish);
                    return (
                      <button
                        key={item.printingId}
                        type="button"
                        role="option"
                        aria-selected={selected}
                        className={m.modalPickerRow}
                        onClick={() => setPick(item)}
                        onDoubleClick={() => enterTerms(item)}
                      >
                        <span className={m.modalPickerThumb} aria-hidden="true">
                          {item.faceUrl && (
                            <img
                              className={m.pickerThumbImg}
                              src={item.faceUrl}
                              alt=""
                              loading="lazy"
                              decoding="async"
                            />
                          )}
                        </span>
                        <span className={m.myMarketRowBody}>
                          <span className={m.myMarketRowTitleLine}>
                            <span className={m.myMarketRowName}>
                              {item.name}
                            </span>
                          </span>
                          <span className={m.myMarketRowMeta}>
                            <SetBadge
                              setCode={item.setCode}
                              setName={setNameOf(item.setCode)}
                              variant="full"
                              size="sm"
                            />
                            {item.collectorNumber && (
                              <span>{`#${item.collectorNumber}`}</span>
                            )}
                            {treatment && <span>{` · ${treatment}`}</span>}
                          </span>
                        </span>
                      </button>
                    );
                  })}
                  {cards.isAppending && (
                    <div className={s.appending}>
                      <span className={s.spinner} aria-hidden="true" />
                    </div>
                  )}
                </>
              ) : cards.state === "failed" ? (
                <div className={m.myMarketEmpty}>
                  <EmptyState title="Couldn’t load cards." />
                </div>
              ) : query.trim().length > 0 && cards.state === "ready" ? (
                <div className={m.myMarketEmpty}>
                  <EmptyState title="No matching cards." />
                </div>
              ) : (
                <div className={m.myMarketEmpty}>
                  <EmptyState
                    illustration="search"
                    title="Search for a card printing."
                  />
                </div>
              )}
            </div>

            <div className={m.splitFooter}>
              <button
                type="button"
                className={m.splitPrimaryBtn}
                disabled={!activePick}
                onClick={() => activePick && enterTerms(activePick)}
              >
                Continue
              </button>
            </div>
          </div>
        </div>
      ) : card ? (
        <div className={m.splitStageGrid}>
          <SplitShowcase item={toShowcaseCard(card)} />

          <div className={m.splitControls}>
            <div className={m.splitTopNav}>
              <button
                type="button"
                className={m.splitBackBtn}
                disabled={source.publishPending}
                onClick={() => {
                  setIsCalendarOpen(false);
                  setStage("pick");
                }}
              >
                <ChevronLeft aria-hidden="true" />
                Change card
              </button>
            </div>

            <div className={m.splitHeader}>
              <p className={m.splitSubtitle}>
                <SetBadge
                  setCode={card.setCode}
                  setName={setNameOf(card.setCode)}
                  variant="full"
                  size="sm"
                />
                {visibleFinishLabel(card.finish) && (
                  <span>{`· ${visibleFinishLabel(card.finish)}`}</span>
                )}
                {price?.state === "ready" && price.currentUsd ? (
                  <span>{`· Now ${usd(price.currentUsd)}`}</span>
                ) : price?.state === "checking" ? (
                  <span>· Checking price…</span>
                ) : null}
              </p>
              <h3 className={`${m.splitTitle} ${s.createQuestionTitle}`}>
                {liveQuestion}
              </h3>
            </div>

            <div
              className={s.createRuleSegmented}
              role="group"
              aria-label="Prediction rule"
            >
              {CONDITIONS.map((entry) => (
                <button
                  key={entry.value}
                  type="button"
                  className={s.createRuleSegment}
                  aria-pressed={condition === entry.value}
                  disabled={source.publishPending}
                  onClick={() => setCondition(entry.value)}
                >
                  {entry.label}
                </button>
              ))}
            </div>

            <div className={s.createFieldPair}>
              <div className={m.splitPriceField}>
                <label className={m.splitFieldLabel} htmlFor={targetId}>
                  Target price
                </label>
                <div
                  className={m.splitPriceInputWrap}
                  data-invalid={
                    touched.target && targetError !== null ? "true" : undefined
                  }
                >
                  <span className={s.createCurrencyPrefix} aria-hidden="true">
                    $
                  </span>
                  <input
                    id={targetId}
                    className={m.modalPriceInput}
                    inputMode="decimal"
                    autoComplete="off"
                    placeholder="0.00"
                    value={target}
                    disabled={source.publishPending}
                    aria-invalid={
                      touched.target && targetError !== null ? true : undefined
                    }
                    onChange={(event) => setTarget(event.currentTarget.value)}
                    onBlur={() =>
                      setTouched((current) => ({ ...current, target: true }))
                    }
                  />
                </div>
              </div>

              <div className={m.splitPriceField}>
                <span className={m.splitFieldLabel} id={`${targetId}-date`}>
                  End date
                </span>
                <button
                  ref={dateButton}
                  type="button"
                  className={s.createDateTrigger}
                  aria-labelledby={`${targetId}-date ${targetId}-date-value`}
                  aria-expanded={isCalendarOpen}
                  data-invalid={
                    touched.date && dateError !== null ? "true" : undefined
                  }
                  disabled={source.publishPending}
                  onClick={() => setIsCalendarOpen((value) => !value)}
                >
                  <CalendarDays aria-hidden="true" />
                  <span
                    id={`${targetId}-date-value`}
                    className={s.createDateValue}
                    data-empty={!deadline ? "true" : undefined}
                  >
                    {deadline ? longDay(deadline) : "Choose date"}
                  </span>
                </button>
              </div>
            </div>

            {isCalendarOpen && (
              <Calendar
                value={deadline}
                schedule={schedule}
                onChoose={(ymd) => {
                  setDeadline(ymd);
                  setTouched((current) => ({ ...current, date: true }));
                  setIsCalendarOpen(false);
                  dateButton.current?.focus();
                }}
                onClose={() => {
                  setIsCalendarOpen(false);
                  dateButton.current?.focus();
                }}
              />
            )}

            <p className={s.createMetaNote}>
              {`Trading closes ${shortDay(utcDay(schedule.closesAt))} · UTC`}
            </p>

            {activeError && (
              <p className={m.modalError} role="alert">
                {activeError}
              </p>
            )}

            <div className={m.splitFooter}>
              <button
                type="button"
                className={m.splitPrimaryBtn}
                disabled={!canCreate}
                onClick={() => {
                  setTouched({ target: true, date: true });
                  if (!canCreate || !card || !deadline) return;
                  source.publish({
                    card,
                    targetUsd: target,
                    condition,
                    deadline,
                    schedule,
                  });
                }}
              >
                {source.publishPending ? "Creating…" : "Create prediction"}
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </Dialog>
  );
}
