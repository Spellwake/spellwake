import { grip } from "../cards/card-interaction.css";
import { schemePrint, planarPrint, visiblePrint, type MatchPrints } from "../../match/match-prints";
import { CardInspectOverlay, type HistoryCard } from "./CardInspectOverlay";
import { MatchCardFace } from "./MatchCardFace";
import { useAccountSummary } from "../../data/account";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import { RangeSlider, TabBar } from "@spellwake/ui";
import { X } from "@spellwake/ui/icons";
import type {
  AppearanceSelection,
  PlayerObject,
} from "@spellwake/application-contracts";
import { foldedFan } from "@spellwake/game-scene";
import { resolveDeckSleeve } from "../../cosmetics/sleeve-catalog";
import { usePaintedSleeveDataUrl } from "../../cosmetics/use-painted-sleeve";
import type { SharedPile, StackBrowserCard } from "../../match/browsed-pile";
import { exposedPileCard, pileSlot } from "../../match/pile-layout";
import * as hud from "./match-hud.css";
import * as s from "./card-overlays.css";

export type { StackBrowserCard } from "../../match/browsed-pile";

type BrowserProps = {
  open: boolean;
  title: string;
  cards: readonly StackBrowserCard[];
  shared?: SharedPile | undefined;
  onChangeZone?: (zone: SharedPile["zone"]) => void;
  faceOf: (object: PlayerObject) => string | undefined;
  onSelectCard: (object: PlayerObject, rect?: DOMRect) => void;
  onInspectCard?: (object: PlayerObject, rect?: DOMRect) => void;
  onClose: () => void;
  /** The action-aware card inspector temporarily owns the modal surface. */
  inspecting?: boolean;
  prints: MatchPrints;
  appearance?: AppearanceSelection | undefined;
  appearances?: ReadonlyMap<string, AppearanceSelection> | undefined;
  libraryBack?: string | undefined;
  reducedMotion?: boolean;
};

type Grab = {
  pointer: number;
  x: number;
  y: number;
  origin: number;
  index: number | null;
  moved: boolean;
};

const clamp = (value: number, low: number, high: number) =>
  Math.max(low, Math.min(high, value));

function publicPrint(card: StackBrowserCard, prints: MatchPrints) {
  if (!card.faceUp) return undefined;
  if (card.planarName) return planarPrint(card.planarName);
  if (card.schemeName) return schemePrint(card.schemeName);
  if (card.revealedFace) {
    const face = card.revealedFace;
    const print = prints.get("name:" + face.name.trim().toLowerCase());
    // Never display a different face of a split card in place of the revealed one.
    if (print?.cardName === face.name && print.typeLine === face.typeLine) return print;
  }
  return undefined;
}

/** Each new pile opens at its top. Inspection preserves the existing view. */
export function FoldedStackBrowser(props: BrowserProps): ReactElement | null {
  return props.open ? <OpenPile key={props.shared?.seatId ?? props.title} {...props} /> : null;
}

function ObjectBack({ appearance }: { appearance: AppearanceSelection | undefined }) {
  const url = usePaintedSleeveDataUrl(appearance ? resolveDeckSleeve(appearance) : null, true, 512);
  return url ? <img src={url} alt="" draggable={false} className={s.inspectCardImg} /> : null;
}

function OpenPile({
  title,
  shared,
  onChangeZone,
  cards,
  faceOf,
  onSelectCard,
  onInspectCard = onSelectCard,
  onClose,
  inspecting: inspectingObject,
  prints,
  appearance,
  appearances,
  libraryBack,
  reducedMotion,
}: BrowserProps): ReactElement {
  const account = useAccountSummary().data?.defaults;
  const selected = appearances ? appearance : account;
  const sleeve = selected ? resolveDeckSleeve(selected) : null;
  const paintedBack = usePaintedSleeveDataUrl(
    sleeve,
    (!appearances || !!appearance) && !libraryBack && cards.some((card) => !card.faceUp),
    512,
  );
  const sleeveUrl = libraryBack ?? paintedBack;
  const dialog = useRef<HTMLDialogElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const grab = useRef<Grab | null>(null);
  const wheel = useRef({ delta: 0, when: 0 });
  const [position, setPosition] = useState({
    cursor: 0,
    first: 0,
    raised: false,
    jump: false,
  });
  const [ability, setAbility] = useState<string | null>(null);
  const [bounds, setBounds] = useState({ width: 0, height: 0 });
  const id = useId();
  const count = cards.length;
  const landscape = !!cards[0]?.planarName;
  const cursor = Math.min(position.cursor, count - 1);
  const current = cards[cursor];
  const [historyCard, setHistoryCard] = useState<(HistoryCard & { rect?: DOMRect | undefined }) | null>(null);
  const inspecting = inspectingObject || !!historyCard;
  const abilityTitle =
    ability && current?.id === ability && current.faceUp
      ? current.fallbackTitle
      : undefined;
  // The track moves the seven-card window. Hover only previews a card
  // within that window and cannot move the origin of a subsequent drag.
  const lastStart = Math.max(0, count - 7);
  const long = lastStart > 0;
  const first = Math.min(position.first, lastStart);
  const center = first + 3;
  const { width, height } = bounds;
  const cardWidth = landscape
    ? Math.min(510, height * .56, width * .92 / (1.28 + .6 * Math.min(6, count - 1)))
    : long
    ? Math.min(310, height * 0.25, width * 0.33)
    : Math.min(
        342,
        height * 0.326,
        (width * 0.93) / (1.38 + 0.615 * (count - 1)),
      );
  const stride = long
    ? Math.min(cardWidth * 0.45, (width * 0.932 - 1.42 * cardWidth) / 8.3)
    : cardWidth * 0.56;
  const step = clamp(stride * 1.1, 26, 120);
  const poses = foldedFan(count, center);

  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element || inspecting) return;
    element.showModal();
    const measure = () =>
      setBounds({ width: element.clientWidth, height: element.clientHeight });
    measure();
    const resize = new ResizeObserver(measure);
    resize.observe(element);
    return () => {
      resize.disconnect();
      element.close();
      grab.current = null;
    };
  }, [inspecting]);

  useLayoutEffect(() => {
    if (!inspecting && !abilityTitle && !dialog.current?.querySelector('[role="tab"]:focus'))
      stage.current?.focus({ preventScroll: true });
  }, [inspecting, abilityTitle, count === 0]);

  function select(index: number, raised = true) {
    if (!count) return;
    const next = clamp(Math.round(index), 0, count - 1);
    const target = clamp(
      first,
      Math.max(0, next - 6),
      Math.min(next, lastStart),
    );
    if (next === cursor && target === first && position.raised === raised)
      return;
    setPosition({
      cursor: next,
      first: target,
      raised,
      jump: Math.abs(target - first) > 7,
    });
  }

  function scrollTo(start: number) {
    const next = clamp(Math.round(start), 0, lastStart);
    setPosition({
      first: next,
      cursor: next === lastStart ? count - 1 : next === 0 ? 0 : next + 3,
      raised: false,
      jump: Math.abs(next - first) > 7,
    });
  }

  function lowerPreview() {
    if (position.raised) setPosition({ ...position, raised: false });
  }

  function inspect(index = cursor, readOnly = false) {
    const current = cards[index];
    if (!current?.faceUp) return;
    const rect = stage.current?.querySelector(`[data-pile-index="${index}"]`)?.getBoundingClientRect();
    if (current.object?.identity.kind === "known") {
      (readOnly ? onInspectCard : onSelectCard)(current.object, rect);
      return;
    }
    const print = publicPrint(current, prints);
    if (print && current.fallbackTitle) {
      setHistoryCard({ id: current.id, name: current.fallbackTitle, print, rect });
    } else if (current.fallbackTitle) {
      select(index);
      setAbility(current.id);
    }
  }

  function back() {
    if (abilityTitle) setAbility(null);
    else onClose();
  }

  function handleKey(event: KeyboardEvent<HTMLDialogElement>) {
    event.stopPropagation();
    if (
      !count ||
      abilityTitle ||
      event.ctrlKey ||
      event.altKey ||
      event.metaKey ||
      event.target instanceof HTMLButtonElement ||
      event.target instanceof HTMLInputElement
    )
      return;
    const moves: Record<string, number> = {
      ArrowLeft: cursor - 1,
      ArrowRight: cursor + 1,
      Home: 0,
      End: count - 1,
      PageUp: cursor - 7,
      PageDown: cursor + 7,
    };
    const next = moves[event.key];
    if (next !== undefined) {
      event.preventDefault();
      select(next);
    } else if (event.key === " " || event.key === "Enter") {
      event.preventDefault();
      if (!event.repeat) inspect();
    }
  }

  if (historyCard) {
    return (
      <CardInspectOverlay
        object={null}
        historyCard={historyCard}
        sourceRect={historyCard.rect}
        fromPile
        onBattlefield={false}
        artUrl={historyCard.print.url ?? undefined}
        prints={prints}
        hasPriority={false}
        commandPending={false}
        onActivateAbility={() => undefined}
        onClose={() => setHistoryCard(null)}
      />
    );
  }

  return (
    <dialog
      ref={dialog}
      className={s.fanBackdrop}
      aria-labelledby={id}
      data-still={reducedMotion || position.jump || !width || undefined}
      onCancel={(event) => {
        event.preventDefault();
        back();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) back();
      }}
      onKeyDown={handleKey}
      onWheel={(event) => {
        event.stopPropagation();
        if (!count || event.ctrlKey || abilityTitle) return;
        const delta =
          Math.abs(event.deltaX) > Math.abs(event.deltaY)
            ? event.deltaX
            : event.deltaY;
        const d = wheel.current;
        if (event.timeStamp - d.when > 180 || delta * d.delta < 0) d.delta = 0;
        d.when = event.timeStamp;
        d.delta += delta * (event.deltaMode ? 32 : 1);
        const steps = Math.trunc(d.delta / 72);
        if (steps) {
          d.delta -= steps * 72;
          if (long) scrollTo(first + steps);
          else select(cursor + steps);
        }
      }}
    >
      {shared && onChangeZone ? (
        <div className={s.pileHeader}>
          <h2 id={id} className={s.pileOwner} aria-label={title}>{shared.owner}</h2>
          <TabBar<SharedPile["zone"]>
            label="Card zone"
            layout="inline"
            tabs={[
              { value: "graveyard", label: "Graveyard", count: shared.graveyard },
              { value: "exile", label: "Exile", count: shared.exile },
            ]}
            value={shared.zone}
            onValueChange={(zone) => {
              if (zone === shared.zone) return;
              grab.current = null;
              wheel.current = { delta: 0, when: 0 };
              setPosition({ cursor: 0, first: 0, raised: false, jump: false });
              onChangeZone(zone);
            }}
          />
        </div>
      ) : (
        <h2 id={id} className={s.fanTitle}>{title}</h2>
      )}
      <div className={s.fanClose}>
        <button
          type="button"
          className={hud.circleHudAction}
          aria-label="Close viewer"
          onClick={onClose}
        >
          <X size={21} aria-hidden="true" />
        </button>
      </div>
      {abilityTitle ? (
        <button type="button" className={s.fanAbility} onClick={back}>
          <strong>{abilityTitle}</strong>
          {current?.fallbackSubtitle}
          {current?.revealedFace && <RevealedDetails face={current.revealedFace} />}
        </button>
      ) : !count ? (
        <p className={s.fanEmpty}>No cards here</p>
      ) : (
        <>
          <div
            ref={stage}
            className={`${s.fanStage} ${grip}`}
            role="listbox"
            aria-labelledby={id}
            aria-orientation="horizontal"
            tabIndex={0}
            aria-activedescendant={id + "-" + cursor}
            style={{
              height: Math.min(height * 0.66, cardWidth * 1.98),
              top: long ? "46%" : undefined,
            }}
            onPointerDown={(event) => {
              if (event.button !== 0 || !event.isPrimary) return;
              const leaf =
                event.target instanceof Element
                  ? event.target.closest<HTMLElement>("[data-pile-index]")
                  : null;
              event.currentTarget.focus({ preventScroll: true });
              event.currentTarget.setPointerCapture(event.pointerId);
              grab.current = {
                pointer: event.pointerId,
                x: event.clientX,
                y: event.clientY,
                origin: long ? first : cursor,
                index: leaf ? Number(leaf.dataset.pileIndex) : null,
                moved: false,
              };
            }}
            onPointerMove={(event) => {
              const start = grab.current;
              if (start && event.buttons && start.pointer === event.pointerId) {
                if (
                  !start.moved &&
                  Math.hypot(start.x - event.clientX, start.y - event.clientY) <
                    6
                )
                  return;
                start.moved = true;
                const target = start.origin + (start.x - event.clientX) / step;
                if (long) scrollTo(target);
                else select(target);
              } else if (event.pointerType === "mouse" && !event.buttons) {
                if (event.target === event.currentTarget) {
                  lowerPreview();
                  return;
                }
                const bounds = event.currentTarget.getBoundingClientRect();
                const index = exposedPileCard(
                  poses,
                  first,
                  cardWidth,
                  stride,
                  event.clientX - bounds.left - bounds.width / 2,
                  event.clientY - bounds.top - bounds.height / 2,
                  landscape,
                );
                if (index !== null && cards[index]?.faceUp) select(index);
                else if (
                  index !== null ||
                  !(
                    event.target instanceof Element &&
                    event.target.closest("[aria-selected=true]")
                  )
                )
                  lowerPreview();
              }
            }}
            onPointerLeave={(event) => {
              if (event.pointerType === "mouse" && !event.buttons)
                lowerPreview();
            }}
            onPointerCancel={() => {
              grab.current = null;
            }}
            onContextMenu={(event) => {
              event.preventDefault();
              event.stopPropagation();
              grab.current = null;
              const item = event.target instanceof Element
                ? event.target.closest<HTMLElement>("[data-pile-index]")
                : null;
              inspect(Number(item?.dataset.pileIndex ?? cursor), true);
            }}
            onClick={(event) => {
              // Wait for the compatibility click on touch so it cannot dismiss the new inspector.
              const press = grab.current;
              grab.current = null;
              if (press?.moved) return;
              const index = press
                ? press.index
                : event.target instanceof Element
                  ? event.target.closest<HTMLElement>("[data-pile-index]")
                      ?.dataset.pileIndex
                  : null;
              if (index == null) onClose();
              else inspect(Number(index));
            }}
          >
            {cards.map((card, index) => {
              const pose = poses[index];
              if (!pose || (long && Math.abs(index - center) > 12)) return null;
              const active = position.raised && index === cursor;
              const visible =
                card.faceUp && card.object?.identity.kind === "known"
                  ? card.object
                  : null;
              const known =
                visible?.identity.kind === "known"
                  ? visible.identity.characteristics
                  : null;
              const label =
                known?.name ?? (card.faceUp ? card.fallbackTitle : undefined);
              const print = visible ? visiblePrint(prints, visible) : publicPrint(card, prints);
              const image = visible ? faceOf(visible) : print?.url;
              const slot = pileSlot(pose, count, cardWidth, stride);
              const tilt = active ? 0 : slot.angle;
              const lift = active ? -0.114 * cardWidth : slot.y;
              const scale = active ? 1.11 : slot.scale;
              return (
                <div
                  key={card.id}
                  id={id + "-" + index}
                  className={s.fanCard}
                  role="option"
                  data-pile-index={index}
                  data-current={index === cursor || undefined}
                  data-playable={Boolean(label && card.playable) || undefined}
                  data-hidden-face={!label || undefined}
                  data-table-back={!label && libraryBack ? true : undefined}
                  aria-selected={active}
                  aria-label={label ?? "Face-down card"}
                  aria-posinset={index + 1}
                  aria-setsize={count}
                  style={{
                    width: cardWidth,
                    aspectRatio: landscape ? "88 / 63" : undefined,
                    zIndex: active ? count + 1 : pose.depth,
                    transform: `translate(-50%, -50%) translate3d(${slot.x}px,${lift}px,0) rotate(${tilt}rad) scale(${scale})`,
                  }}
                >
                  {!label ? (
                    sleeveUrl ? (
                      <img src={sleeveUrl} alt="" draggable={false} className={s.inspectCardImg} />
                    ) : (
                      <ObjectBack appearance={card.object ? appearances?.get(card.object.ownerSeatId) : undefined} />
                    )
                  ) : image && landscape ? (
                    <img src={image} alt={label} draggable={false} className={s.fanPlane} />
                  ) : image ? (
                    <MatchCardFace
                      url={image}
                      name={label}
                      print={print}
                      className={s.inspectCardImg}
                    />
                  ) : (
                    <div className={s.fanCardFallback}>
                      <strong>{label}</strong>
                      <span>{known?.typeLine ?? card.fallbackSubtitle}</span>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
          {long && (
            <div
              className={s.fanScrubWrap}
              style={{
                top: height * 0.46 + Math.min(height * 0.29, cardWidth * 1.105),
              }}
            >
              <RangeSlider
                label={`Browse ${title}`}
                min={0}
                max={lastStart}
                step={1}
                value={first}
                valueText={`Cards ${first + 1} to ${first + 7} of ${count}`}
                onValueChange={scrollTo}
              />
            </div>
          )}
        </>
      )}
    </dialog>
  );
}

function RevealedDetails({ face }: { face: NonNullable<StackBrowserCard["revealedFace"]> }) {
  return (
    <>
      {face.manaCost && <span>{face.manaCost}</span>}
      {face.rulesText && <span>{face.rulesText}</span>}
      {face.printedPower !== null && face.printedToughness !== null &&
        <span>{face.printedPower}/{face.printedToughness}</span>}
      {face.printedLoyalty !== null && <span>Loyalty {face.printedLoyalty}</span>}
      {face.printedDefense !== undefined && <span>Defense {face.printedDefense}</span>}
    </>
  );
}
