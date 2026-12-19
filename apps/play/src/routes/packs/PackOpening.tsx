import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent,
  type ReactElement,
  type RefObject,
} from "react";
import { loadFoilCardStage, type Rect } from "@spellwake/booster-pack";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { ArrowRight, X } from "@spellwake/ui/icons";
import { ActionButton } from "@spellwake/ui";
import type {
  Opening,
  PackCard,
  SealedGrantItem,
} from "../../collection/pack-sources";
import {
  SealedProduct3D,
  classifyMtgjsonProductLine,
  resolveSealedModelKind,
  type SealedProductModelKind,
} from "@spellwake/sealed-products";
import { SetBadge } from "../../components/SetBadge";
import { MAGIC_CARD_BACK_URL } from "../../cosmetics/card-backs";
import { visibleFinishLabel } from "../../cosmetics/card-foils";
import { useActiveDiceId } from "../../cosmetics/use-active-playmat";
import { stripLeadingSetName } from "../../data/sealed-product-name";
import { motionLanguage as m } from "../../lib/motion";
import { CardFace } from "../cards/CardFace";
import {
  CardZoomOverlay,
  StageZoomOverlay,
  computeCardZoomOrigin,
  computeZoomOrigin,
  resolveZoomCardRotation,
  type CardZoomOrigin,
} from "../cards/CardZoomOverlay";
import { OpeningStage } from "./OpeningStage";
import { SealedOpeningStage } from "./SealedOpeningStage";
import {
  SealedProductStill,
  buildSealedProductSkin,
} from "./SealedProductStill";
import { useSetShowcaseArt, useSetSymbol } from "./pack-assets";
import * as s from "./packs.css";

// Open another removes the focused button while the next pack resolves.
// Keep keyboard commands in the modal without stealing focus from Close.
function restoreOpeningFocus(button: HTMLButtonElement | null): void {
  if (button?.closest("dialog")?.open && document.activeElement === document.body) {
    button.focus({ preventScroll: true });
  }
}

function isFoilFinish(finish: string | null | undefined): boolean {
  const normalized = (finish ?? "").trim().toLowerCase();
  return normalized !== "" && normalized !== "nonfoil" && normalized !== "non-foil";
}

function formatOpeningHeading(
  setName: string | undefined,
  product: string,
): string {
  const trimmedSet = setName?.trim() ?? "";
  const trimmedProduct = product.trim();
  if (!trimmedSet) return trimmedProduct;
  const suffix = stripLeadingSetName(trimmedSet, trimmedProduct);
  if (!suffix || suffix.toLowerCase() === trimmedSet.toLowerCase()) {
    return trimmedSet;
  }
  return `${trimmedSet} — ${suffix}`;
}

function PackCardSlot({
  card,
  index,
  isUp,
  isLifted,
  isRevealingAll,
  sweepOrder,
  reduce,
  staged,
  onReveal,
  onInspect,
}: {
  card: PackCard;
  index: number;
  isUp: boolean;
  isLifted: boolean;
  isRevealingAll: boolean;
  sweepOrder: number;
  reduce: boolean;
  staged: boolean;
  onReveal: () => void;
  onInspect: (rect: DOMRect) => void;
}): ReactElement {
  const liRef = useRef<HTMLLIElement>(null);
  const tiltRef = useRef<HTMLDivElement>(null);
  const [hasSettled, setHasSettled] = useState(reduce || staged);

  const handlePointerMove = (event: PointerEvent<HTMLDivElement>): void => {
    if (reduce) return;
    const node = tiltRef.current;
    if (!node) return;
    const rect = event.currentTarget.getBoundingClientRect();
    const nx = ((event.clientX - rect.left) / Math.max(1, rect.width)) * 2 - 1;
    const ny = ((event.clientY - rect.top) / Math.max(1, rect.height)) * 2 - 1;
    node.style.transform = `perspective(900px) rotateX(${(-ny * 10).toFixed(2)}deg) rotateY(${(nx * 12).toFixed(2)}deg) scale(1.045)`;
  };

  const handlePointerLeave = (): void => {
    const node = tiltRef.current;
    if (node) node.style.transform = "";
  };

  const finishText = visibleFinishLabel(card.finish);
  const foil = isFoilFinish(card.finish);

  return (
    <motion.li
      ref={liRef}
      initial={reduce || staged ? false : { opacity: 0, y: 36, scale: 0.94 }}
      animate={{ opacity: isLifted ? 0 : 1, y: 0, scale: 1 }}
      transition={{
        opacity: { duration: hasSettled || isLifted ? 0 : m.duration.scene },
        duration: m.duration.scene,
        ease: m.ease.arrive,
        delay:
          reduce || staged || hasSettled || isLifted
            ? 0
            : Math.min(index, 18) * 0.032,
      }}
      onAnimationComplete={() => {
        if (!hasSettled) setHasSettled(true);
      }}
    >
      <div
        ref={tiltRef}
        className={s.slotTilt}
        onPointerMove={handlePointerMove}
        onPointerLeave={handlePointerLeave}
      >
        <motion.button
          type="button"
          className={s.slot}
          data-card-slot=""
          aria-label={
            isUp
              ? finishText
                ? `Inspect ${card.name}, ${finishText}`
                : `Inspect ${card.name}`
              : `Reveal card ${index + 1}`
          }
          onClick={(event) => {
            if (!isUp) onReveal();
            else {
              const slotRect =
                liRef.current?.getBoundingClientRect() ??
                event.currentTarget.getBoundingClientRect();
              onInspect(slotRect);
            }
          }}
          initial={false}
          animate={{ rotateY: isUp ? 180 : 0 }}
          transition={{
            rotateY: {
              duration: reduce ? 0 : 0.32,
              ease: m.ease.travel,
              delay:
                reduce || !isRevealingAll || sweepOrder < 0
                  ? 0
                  : sweepOrder * 0.035,
            },
          }}
        >
          <span className={s.side}>
            <img
              className={s.backImage}
              src={MAGIC_CARD_BACK_URL}
              alt=""
            />
          </span>
          <span className={s.front}>
            <CardFace
              url={card.faceUrl}
              name={card.name}
              finish={card.finish}
              setCode={card.setCode}
              collectorNumber={card.collectorNumber}
              layout={card.layout}
              promoTypes={card.promoTypes}
              neonColor={card.neonColor}
              patternKind={card.patternKind}
              serialNumber={card.serialNumber}
              borderColor={card.borderColor}
              squareCorners={card.squareCorners}
              interactiveFoil={isUp && foil}
              foilIdleMotion="hover-only"
              loading="eager"
            />
          </span>
        </motion.button>
      </div>
    </motion.li>
  );
}

function computeSealedGrantZoomOrigin(
  rect: DOMRect,
  modelKind: SealedProductModelKind,
): CardZoomOrigin {
  // Booster pack stills use `fillHeight` inside the 63:88 slot so their 1:1 canvas
  // spans `rect.height x rect.height`; other sealed boxes fit within `rect.width`.
  const visualSize = modelKind === "booster_pack" ? rect.height : rect.width;
  const cx = rect.left + rect.width / 2;
  const cy = rect.top + rect.height / 2;
  const squareRect = new DOMRect(
    cx - visualSize / 2,
    cy - visualSize / 2,
    visualSize,
    visualSize,
  );
  return computeZoomOrigin(squareRect, {
    aspectRatio: 1,
    maxWidth: 500,
  });
}

function SealedGrantSlot({
  grant,
  index,
  staged,
  isLifted,
  reduce,
  onInspect,
}: {
  grant: SealedGrantItem;
  index: number;
  staged: boolean;
  isLifted: boolean;
  reduce: boolean;
  onInspect: (rect: DOMRect) => void;
}): ReactElement {
  const liRef = useRef<HTMLLIElement>(null);
  const tiltRef = useRef<HTMLDivElement>(null);
  const [hasSettled, setHasSettled] = useState(reduce || staged);

  const handlePointerMove = (event: PointerEvent<HTMLDivElement>): void => {
    if (reduce) return;
    const node = tiltRef.current;
    if (!node) return;
    const rect = event.currentTarget.getBoundingClientRect();
    const nx = ((event.clientX - rect.left) / Math.max(1, rect.width)) * 2 - 1;
    const ny = ((event.clientY - rect.top) / Math.max(1, rect.height)) * 2 - 1;
    node.style.transform = `perspective(900px) rotateX(${(-ny * 10).toFixed(2)}deg) rotateY(${(nx * 12).toFixed(2)}deg) scale(1.045)`;
  };

  const handlePointerLeave = (): void => {
    const node = tiltRef.current;
    if (node) node.style.transform = "";
  };

  return (
    <motion.li
      ref={liRef}
      initial={reduce || staged ? false : { opacity: 0, y: 40, scale: 0.94 }}
      animate={{ opacity: isLifted ? 0 : 1, y: 0, scale: 1 }}
      onAnimationComplete={() => {
        if (!hasSettled) setHasSettled(true);
      }}
      transition={{
        opacity: { duration: hasSettled || isLifted ? 0 : m.duration.scene },
        duration: hasSettled ? 0 : m.duration.scene,
        ease: m.ease.arrive,
        delay:
          reduce || hasSettled || isLifted ? 0 : Math.min(index, 18) * m.stagger,
      }}
    >
      <div
        ref={tiltRef}
        className={s.slotTilt}
        onPointerMove={handlePointerMove}
        onPointerLeave={handlePointerLeave}
      >
        <button
          type="button"
          className={s.sealedGrantSlot}
          data-sealed-slot=""
          aria-label={`Inspect ${grant.title}`}
          onClick={(event) => {
            const slotRect =
              liRef.current?.getBoundingClientRect() ??
              event.currentTarget.getBoundingClientRect();
            onInspect(slotRect);
          }}
        >
          <SealedProductStill
            modelKind={grant.modelKind}
            setCode={grant.setCode ?? "MTG"}
            setName={grant.setName}
            title={grant.title}
            artUrl={grant.keyArtUrl}
            productLine={grant.productLine}
            packCount={grant.packCount}
            eager
            fillHeight={grant.modelKind === "booster_pack"}
            className={s.sealedGrantStill}
          />
        </button>
      </div>
    </motion.li>
  );
}

function ZoomedSealedModel({
  grant,
  size,
}: {
  grant: SealedGrantItem;
  size: number;
}): ReactElement {
  const [modelReady, setModelReady] = useState(false);
  const code = grant.setCode ?? "MTG";
  const symbol = useSetSymbol(code, grant.setName);
  const diceId = useActiveDiceId();
  const showcase = useSetShowcaseArt(symbol.code ?? code, grant.modelKind !== "booster_pack" || !grant.keyArtUrl);
  useEffect(() => {
    setModelReady(false);
  }, [grant.key]);
  const skin = useMemo(
    () =>
      buildSealedProductSkin({
        setCode: symbol.code ?? code,
        setName: grant.setName,
        title: grant.title,
        productLine: grant.productLine,
        symbolUrl: symbol.url,
        artUrl: grant.keyArtUrl ?? showcase.artUrl,
        secondaryArtUrl: showcase.secondaryArtUrl,
        commanderCardUrl: showcase.commanderCardUrl,
        dropCardUrls: showcase.dropCardUrls,
        ...(grant.packCount ? { packCount: grant.packCount } : {}),
        diceId,
      }),
    [
      symbol.code,
      code,
      grant.setName,
      grant.title,
      grant.productLine,
      symbol.url,
      grant.keyArtUrl,
      showcase.artUrl,
      showcase.secondaryArtUrl,
      showcase.commanderCardUrl,
      showcase.dropCardUrls,
      grant.packCount,
      diceId,
    ],
  );

  return (
    <div
      className={s.sealedZoomSubject}
      style={{ width: `${size}px`, height: `${size}px` }}
    >
      {!modelReady && (
        <SealedProductStill
          modelKind={grant.modelKind}
          setCode={code}
          setName={grant.setName}
          title={grant.title}
          artUrl={grant.keyArtUrl}
          productLine={grant.productLine}
          packCount={grant.packCount}
          eager
          className={s.sealedZoomStill}
        />
      )}
      <SealedProduct3D
        kind={grant.modelKind}
        skin={skin}
        size={size}
        interactive
        onReady={() => setModelReady(true)}
      />
    </div>
  );
}

const STATUS: Record<
  "opening" | "unconfirmed" | "checking" | "loading",
  string
> = {
  opening: "Opening…",
  unconfirmed: "Still checking this opening…",
  checking: "Still checking this opening…",
  loading: "Loading contents…",
};

/** Where an element sits in the viewport. */
function viewportRect(element: Element): Rect {
  const box = element.getBoundingClientRect();
  return { x: box.left, y: box.top, width: box.width, height: box.height };
}

/**
 * The opening stage, borderless over the whole window. While the opening is
 * unresolved it cannot be closed: X is disabled and Escape does nothing. Once
 * the cards are known, each is a button that turns it over, Reveal all turns
 * the rest, and Done or X closes. The cards are owned either way.
 *
 * Where motion is welcome the pack is staged in 3D: it lifts off the shelf,
 * waits while the opening resolves, tears open and deals the cards face down
 * onto their slots, where the page's own cards take over. A click or key
 * press lands them at once.
 */
export function PackOpening({
  opening,
  setName,
  setCode,
  artUrl,
  canOpenAnother,
  onCheck,
  onClose,
  onOpenAnother,
  returnFocusRef,
}: {
  opening: Opening;
  /** The opened pack's set, which colours its wrapper. */
  setName: string | undefined;
  /** Its set code, which finds the set's symbol. */
  setCode: string | null;
  /** Full-bleed Scryfall key art for the 3D wrapper. */
  artUrl?: string | null;
  canOpenAnother: boolean;
  onCheck: () => void;
  onClose: () => void;
  onOpenAnother: () => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}): ReactElement {
  const dialog = useRef<HTMLDialogElement>(null);
  const done = useRef<HTMLButtonElement>(null);
  const reduce = useReducedMotion() ?? false;
  const [revealed, setRevealed] = useState<ReadonlySet<string>>(new Set());
  const [isRevealingAll, setIsRevealingAll] = useState(false);
  const [inspectedIndex, setInspectedIndex] = useState<number | null>(null);
  const [liftedIndex, setLiftedIndex] = useState<number | null>(null);
  const [inspectOrigin, setInspectOrigin] = useState<CardZoomOrigin | null>(null);
  const [inspectedGrantIndex, setInspectedGrantIndex] = useState<number | null>(
    null,
  );
  const [liftedGrantIndex, setLiftedGrantIndex] = useState<number | null>(null);
  const [grantInspectOrigin, setGrantInspectOrigin] =
    useState<CardZoomOrigin | null>(null);
  const revealSweepOrderRef = useRef<Map<string, number>>(new Map());
  const cards = useMemo(
    () => {
      const raw = opening.cards;
      if (!raw) return null;
      // Keep a fixed deck's face card first, as it appeared inside the box.
      return raw[0]?.reveal === "known" ? raw : [...raw].reverse();
    },
    [opening.cards],
  );
  // Expand sealed grants by quantity so each individual booster pack or box
  // animates out into the grid just like individual cards.
  const sealedGrants = useMemo(
    () =>
      (opening.sealedGrants ?? []).flatMap((grant) =>
        Array.from({ length: Math.max(1, grant.quantity) }, (_, copy) => ({
          ...grant,
          key: `${grant.key}-${copy}`,
        })),
      ),
    [opening.sealedGrants],
  );
  const inspectedGrant =
    inspectedGrantIndex !== null
      ? (sealedGrants[inspectedGrantIndex] ?? null)
      : null;
  const hasResult = cards !== null || sealedGrants.length > 0;
  const resolvedProductLine =
    opening.productLine ??
    classifyMtgjsonProductLine(undefined, undefined, opening.product);
  const resolvedModelKind =
    opening.modelKind ?? resolveSealedModelKind(resolvedProductLine, opening.product);
  const isBoosterPackStage = resolvedModelKind === "booster_pack";
  const isResolved = opening.stage === "opened";
  const isAllRevealed =
    hasResult &&
    (!cards || cards.every((card) => revealed.has(card.key)));
  // Each opening in this stage is a round; Open another starts the next.
  const [round, setRound] = useState(0);
  const [isStaged, setIsStaged] = useState(!reduce);
  const [landedRound, setLandedRound] = useState(-1);
  const [slots, setSlots] = useState<readonly Rect[] | null>(null);
  const hadCards = useRef(false);
  const finishRef = useRef<(() => void) | null>(null);
  const packArea = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const wrapperSetName = useRef(setName);
  const wrapperSet = useRef(setName ?? opening.product);
  const wrapperCode = useRef(setCode);
  if (setName) {
    wrapperSetName.current = setName;
    wrapperSet.current = setName;
  }
  if (setCode) wrapperCode.current = setCode;
  const headingSetName = setName ?? wrapperSetName.current;
  const headingSetCode = setCode ?? wrapperCode.current;
  const headingText = formatOpeningHeading(headingSetName, opening.product);
  const inspectedCard =
    inspectedIndex !== null && cards ? (cards[inspectedIndex] ?? null) : null;
  const [from] = useState(() => {
    const wrapper = returnFocusRef.current
      ?.closest("li")
      ?.querySelector("[data-pack-wrapper]");
    return wrapper ? viewportRect(wrapper) : undefined;
  });
  const staged = isStaged && !reduce;
  const isLanded = !staged || landedRound === round;
  useEffect(() => {
    if (hasResult) hadCards.current = true;
    else if (hadCards.current) {
      hadCards.current = false;
      setRound((current) => current + 1);
      setSlots(null);
      setIsStaged(!reduce);
    }
  }, [hasResult, reduce]);
  useLayoutEffect(() => {
    if (body.current) body.current.scrollTop = 0;
  }, [round]);
  // The slots are laid out (unseen) before the deal, so it can aim at them (single booster packs).
  useLayoutEffect(() => {
    if (!staged || !isBoosterPackStage || !cards || slots || !list.current) return;
    setSlots(
      [...list.current.querySelectorAll("[data-card-slot]")].map(viewportRect),
    );
  }, [staged, isBoosterPackStage, cards, slots]);
  const skip = (): void => {
    if (hasResult && !isLanded) finishRef.current?.();
  };

  // Known cards (precons, buy-a-box promos, bundle lands) start face-up immediately;
  // mystery cards (booster packs, prerelease foil promo) start face-down.
  useEffect(() => {
    const initialRevealed = new Set<string>();
    if (cards) {
      for (const card of cards) {
        if (card.reveal === "known") {
          initialRevealed.add(card.key);
        }
      }
    }
    setRevealed(initialRevealed);
    setIsRevealingAll(false);
    setInspectedIndex(null);
    setLiftedIndex(null);
    setInspectedGrantIndex(null);
    setLiftedGrantIndex(null);
    revealSweepOrderRef.current = new Map();
  }, [opening.packId, cards, sealedGrants]);
  useEffect(() => {
    const element = dialog.current;
    if (element && !element.open) element.showModal();
    const returnTo = returnFocusRef.current;
    return () => {
      // The pack's own button, or the library heading when the last pack has gone.
      window.setTimeout(() => {
        const target =
          returnTo?.isConnected === true
            ? returnTo
            : document.querySelector<HTMLElement>("[data-packs-heading]");
        target?.focus();
      });
    };
  }, [returnFocusRef]);
  useEffect(() => {
    void loadFoilCardStage();
  }, []);
  // Reveal all leaves focus on Done once the last card has turned.
  useEffect(() => {
    if (isRevealingAll && isAllRevealed) done.current?.focus();
  }, [isRevealingAll, isAllRevealed]);

  const close = (): void => {
    if (isResolved) onClose();
  };
  const revealAll = (): void => {
    if (!cards) return;
    const sweepOrder = new Map<string, number>();
    let order = 0;
    for (const card of cards) {
      if (!revealed.has(card.key)) {
        sweepOrder.set(card.key, order);
        order += 1;
      }
    }
    revealSweepOrderRef.current = sweepOrder;
    setIsRevealingAll(true);
    setRevealed(new Set(cards.map((card) => card.key)));
  };
  const stepInspected = (delta: -1 | 1): void => {
    if (!cards || inspectedIndex === null) return;
    for (let step = 1; step <= cards.length; step += 1) {
      const nextIndex = (inspectedIndex + delta * step + cards.length) % cards.length;
      const candidate = cards[nextIndex];
      if (candidate && revealed.has(candidate.key)) {
        const slotElement = list.current?.querySelectorAll("[data-card-slot]")[nextIndex];
        if (slotElement) {
          const isSideways =
            resolveZoomCardRotation({
              layout: candidate.layout,
              typeLine: candidate.typeLine,
            }) === 90;
          setInspectOrigin(
            computeCardZoomOrigin(slotElement.getBoundingClientRect(), {
              rotated: isSideways,
            }),
          );
        }
        setLiftedIndex(nextIndex);
        setInspectedIndex(nextIndex);
        return;
      }
    }
  };

  const previewCardUrls = useMemo(() => {
    if (!cards?.length) return [];
    const seen = new Set<string>();
    const urls: string[] = [];
    for (const card of cards) {
      if (card.faceUrl && !seen.has(card.faceUrl)) {
        seen.add(card.faceUrl);
        urls.push(card.faceUrl);
        if (urls.length >= 6) break;
      }
    }
    return urls;
  }, [cards]);

  const stepInspectedGrant = (delta: -1 | 1): void => {
    if (sealedGrants.length === 0 || inspectedGrantIndex === null) return;
    const nextIndex =
      (inspectedGrantIndex + delta + sealedGrants.length) % sealedGrants.length;
    const nextGrant = sealedGrants[nextIndex];
    const slotElement = list.current?.querySelectorAll("[data-sealed-slot]")[
      nextIndex
    ];
    if (slotElement && nextGrant) {
      setGrantInspectOrigin(
        computeSealedGrantZoomOrigin(
          slotElement.getBoundingClientRect(),
          nextGrant.modelKind,
        ),
      );
    }
    setLiftedGrantIndex(nextIndex);
    setInspectedGrantIndex(nextIndex);
  };

  return (
    <dialog
      ref={dialog}
      className={s.stage}
      aria-labelledby="pack-opening-title"
      aria-busy={!isResolved || !isLanded || undefined}
      onKeyDown={(event) => {
        if (inspectedIndex !== null || inspectedGrantIndex !== null) return;
        if (!isLanded && (event.key === "Enter" || event.key === " ")) {
          event.preventDefault();
          skip();
        }
      }}
      onCancel={(event) => {
        // Escape closes inspection first, then a resolved opening.
        event.preventDefault();
        if (inspectedGrantIndex !== null) {
          setInspectedGrantIndex(null);
          return;
        }
        if (inspectedIndex !== null) {
          setInspectedIndex(null);
          return;
        }
        close();
      }}
    >
      {/* Keep the grid mounted under the stage so real contents are ready for the deal. */}
      {staged && !isLanded && isBoosterPackStage && (
        <OpeningStage
          key={round}
          setName={wrapperSet.current}
          setCode={wrapperCode.current}
          artUrl={artUrl ?? null}
          product={opening.product}
          cardBackUrl={MAGIC_CARD_BACK_URL}
          from={round === 0 ? from : undefined}
          areaRef={packArea}
          slots={slots}
          finishRef={finishRef}
          onLanded={() => setLandedRound(round)}
          onUnavailable={() => setIsStaged(false)}
        />
      )}
      {staged && !isLanded && !isBoosterPackStage && (
        <SealedOpeningStage
          key={round}
          modelKind={resolvedModelKind}
          productLine={resolvedProductLine}
          setName={wrapperSet.current}
          setCode={wrapperCode.current}
          artUrl={artUrl ?? null}
          product={opening.product}
          contentsRef={list}
          packCount={opening.packCount ?? (sealedGrants.length || null)}
          hasSealedGrants={sealedGrants.length > 0}
          previewCardUrls={previewCardUrls}
          isResolved={isResolved && hasResult}
          finishRef={finishRef}
          onLanded={() => setLandedRound(round)}
        />
      )}
      <div className={s.stageInner}>
        <div className={s.stageHead}>
          <h2 className={s.stageTitle} id="pack-opening-title">
            {headingSetCode && (
              <span className={s.stageTitleSymbol}>
                <SetBadge
                  setCode={headingSetCode}
                  setName={headingSetName}
                  variant="icon"
                  size="md"
                />
              </span>
            )}
            <span>{headingText}</span>
          </h2>
          <button
            type="button"
            className={s.stageClose}
            aria-label="Close"
            disabled={!isResolved}
            onClick={close}
          >
            <X aria-hidden="true" />
          </button>
        </div>
        <div ref={body} className={s.stageBody}>
          {staged && (opening.stage !== "opened" || !hasResult) && (
            <div className={s.packArea} ref={packArea} />
          )}
          {opening.stage !== "opened" || !hasResult ? (
            <div
              className={staged ? s.statusStaged : s.status}
              role="status"
              aria-label={
                STATUS[opening.stage === "opened" ? "loading" : opening.stage]
              }
            >
              <span className={s.spinner} aria-hidden="true" />
              {(opening.stage === "unconfirmed" ||
                opening.stage === "checking") && (
                <ActionButton
                  treatment="compact-form"
                  emphasis="primary"
                  pending={opening.stage === "checking"}
                  onClick={onCheck}
                >
                  Check opening
                </ActionButton>
              )}
            </div>
          ) : (
            <ul
              ref={list}
              className={isLanded ? s.cards : s.cardsDealing}
              aria-label="Contents from this opening"
              inert={!isLanded}
            >
              {sealedGrants.map((grant, index) => (
                <SealedGrantSlot
                  key={grant.key}
                  grant={grant}
                  staged={staged}
                  index={index}
                  isLifted={liftedGrantIndex === index}
                  reduce={reduce}
                  onInspect={(rect) => {
                    setGrantInspectOrigin(
                      computeSealedGrantZoomOrigin(rect, grant.modelKind),
                    );
                    setLiftedGrantIndex(index);
                    setInspectedGrantIndex(index);
                  }}
                />
              ))}
              {(cards ?? []).map((card, index) => (
                <PackCardSlot
                  key={card.key}
                  card={card}
                  index={sealedGrants.length + index}
                  isUp={revealed.has(card.key)}
                  isLifted={liftedIndex === index}
                  isRevealingAll={isRevealingAll}
                  sweepOrder={revealSweepOrderRef.current.get(card.key) ?? -1}
                  reduce={reduce}
                  staged={staged}
                  onReveal={() => {
                    revealSweepOrderRef.current.delete(card.key);
                    setRevealed((current) => new Set(current).add(card.key));
                  }}
                  onInspect={(rect) => {
                    const isSideways =
                      resolveZoomCardRotation({
                        layout: card.layout,
                        typeLine: card.typeLine,
                      }) === 90;
                    setInspectOrigin(
                      computeCardZoomOrigin(rect, { rotated: isSideways }),
                    );
                    setLiftedIndex(index);
                    setInspectedIndex(index);
                  }}
                />
              ))}
            </ul>
          )}
        </div>
        {isResolved && hasResult && (
          <div className={s.actions}>
            <AnimatePresence mode="wait" initial={false}>
              {!isLanded ? (
                <motion.div
                  key="skip"
                  className={s.actionsGroup}
                  initial={reduce ? false : { opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  {...(!reduce ? { exit: { opacity: 0, y: -6 } } : {})}
                  transition={{ duration: 0.18, ease: m.ease.arrive }}
                >
                  <ActionButton ref={restoreOpeningFocus} treatment="compact-form" onClick={skip}>
                    Skip
                  </ActionButton>
                </motion.div>
              ) : !isAllRevealed ? (
                <motion.div
                  key="reveal"
                  className={s.actionsGroup}
                  initial={reduce ? false : { opacity: 0, y: 8 }}
                  animate={{ opacity: 1, y: 0 }}
                  {...(!reduce ? { exit: { opacity: 0, y: -6 } } : {})}
                  transition={{ duration: 0.2, ease: m.ease.arrive }}
                >
                  <ActionButton ref={restoreOpeningFocus} treatment="compact-form" onClick={revealAll}>
                    Reveal all
                  </ActionButton>
                </motion.div>
              ) : (
                <motion.div
                  key="done"
                  className={s.actionsGroup}
                  initial={reduce ? false : { opacity: 0, y: 12, scale: 0.97 }}
                  animate={{ opacity: 1, y: 0, scale: 1 }}
                  {...(!reduce ? { exit: { opacity: 0, y: -6 } } : {})}
                  transition={{ duration: 0.28, ease: m.ease.arrive }}
                >
                  <ActionButton
                    ref={done}
                    treatment="compact-form"
                    onClick={close}
                  >
                    Done
                  </ActionButton>
                  {canOpenAnother && (
                    <ActionButton
                      treatment="compact-form"
                      emphasis="primary"
                      className={s.openAnotherBtn}
                      onClick={onOpenAnother}
                    >
                      <span>Open another</span>
                      <span className={s.openAnotherArrow} aria-hidden="true">
                        <ArrowRight size={15} style={{ display: "block" }} />
                      </span>
                    </ActionButton>
                  )}
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        )}
      </div>
      <CardZoomOverlay
        card={
          inspectedCard
            ? {
                url: inspectedCard.faceUrl,
                name: inspectedCard.name,
                finish: inspectedCard.finish,
                setCode: inspectedCard.setCode,
                layout: inspectedCard.layout,
                typeLine: inspectedCard.typeLine,
                collectorNumber: inspectedCard.collectorNumber,
                promoTypes: inspectedCard.promoTypes,
                neonColor: inspectedCard.neonColor,
                patternKind: inspectedCard.patternKind,
                serialNumber: inspectedCard.serialNumber,
                borderColor: inspectedCard.borderColor,
                squareCorners: inspectedCard.squareCorners,
              }
            : null
        }
        origin={inspectOrigin}
        onClose={() => setInspectedIndex(null)}
        onExitComplete={() => setLiftedIndex(null)}
        onStep={stepInspected}
        portal={false}
      />
      <StageZoomOverlay
        isOpen={inspectedGrant !== null}
        ariaLabel={inspectedGrant?.title ?? "Inspect sealed product"}
        origin={grantInspectOrigin}
        onClose={() => setInspectedGrantIndex(null)}
        onExitComplete={() => setLiftedGrantIndex(null)}
        {...(sealedGrants.length > 1 ? { onStep: stepInspectedGrant } : {})}
        portal={false}
      >
        {inspectedGrant && (
          <ZoomedSealedModel
            grant={inspectedGrant}
            size={grantInspectOrigin?.width ?? 480}
          />
        )}
      </StageZoomOverlay>
    </dialog>
  );
}
