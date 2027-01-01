import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import {
  CardInteractionController,
  computeDecisionTrayLayout,
  resolveDecisionDropTarget,
  type LiveMatchSceneHandle,
  type LivePhysicalDecisionCard,
  type LivePhysicalDecisionDrag,
  type LivePhysicalDecisionTrayBounds,
  type LivePhysicalDecisionTrayState,
  type LivePhysicalDecisionZone,
  type LiveSceneCard,
  type PhysicalDecisionTrayLayout,
} from "@spellwake/game-scene";
import type { CompositedTriggerCardSpec } from "./trigger-card-spec";
import {
  useStackAbilityFaces,
  type StackAbilitySpecEntry,
} from "./stack-ability-faces";
import { orderedCardInsertion } from "../../match/card-order";

export type PhysicalCardMove = {
  reorder?: ((to: number) => void) | undefined;
  transfer?: ((zone: string, to: number | undefined) => void) | undefined;
};

export type PhysicalDecisionCardRegistration = {
  readonly zoneId: string;
  readonly zoneLabel: string;
  readonly index: number;
  readonly card: LivePhysicalDecisionCard;
  readonly triggerSpec?: CompositedTriggerCardSpec | undefined;
};

export type PhysicalDecisionHostValue = {
  readonly active: boolean;
  readonly hasPhysicalCards: boolean;
  readonly layout: PhysicalDecisionTrayLayout | null;
  readonly stageOffset: { readonly left: number; readonly top: number };
  readonly activeDragKey: string | null;
  readonly interaction: CardInteractionController;
  readonly sceneRef: React.RefObject<LiveMatchSceneHandle | null>;
  readonly defaultDeck: LiveSceneCard["deck"] | undefined;
  readonly originPileKey: string | undefined;
  registerZone: (zoneId: string, label: string) => () => void;
  registerCard: (entry: PhysicalDecisionCardRegistration) => () => void;
  setZoneScroll: (zoneId: string, offset: number) => void;
  getZoneScroll: (zoneId: string) => number;
  setPeeking: (peeking: boolean) => void;
  setHover: (key: string | null) => void;
  setFocus: (key: string | null) => void;
  setSelectedZone: (zoneId: string | null) => void;
  setTrayBounds: (bounds: LivePhysicalDecisionTrayBounds | null) => void;
  setDrag: (drag: LivePhysicalDecisionDrag | null) => void;
};

const PhysicalDecisionContext = createContext<PhysicalDecisionHostValue | null>(
  null,
);

export function usePhysicalDecisionHost(): PhysicalDecisionHostValue | null {
  return useContext(PhysicalDecisionContext);
}

/**
 * Coordinates physical 3D decision card trays (Scry, Surveil, Ordering, Search,
 * Partition, KeepTapped, Prompt Objects, DraftCards, ChoosePile) between the
 * lightweight HTML decision controls and `live-match-scene.ts`.
 *
 * HTML decision controls own ONLY zone headings, hit buttons, badges, and
 * Undo/Confirm/Cancel actions — ZERO card-face images and ZERO `cloneNode(true)`.
 */
export function usePhysicalDecisionTrayHost(options: {
  sceneRef: React.RefObject<LiveMatchSceneHandle | null>;
  decisionId: string | null;
  defaultDeck: LiveSceneCard["deck"] | undefined;
  originPileKey: string | undefined;
}): {
  contextValue: PhysicalDecisionHostValue;
  decisionTray: LivePhysicalDecisionTrayState | null;
} {
  const { sceneRef, decisionId, defaultDeck, originPileKey } = options;
  const interactionRef = useRef<CardInteractionController | null>(null);
  if (!interactionRef.current) {
    interactionRef.current = new CardInteractionController();
  }
  const interaction = interactionRef.current;
  const zoneRegistryRef = useRef(
    new Map<string, { label: string; order: number }>(),
  );
  const zoneOrderSeqRef = useRef(0);
  const registrationsRef = useRef(
    new Map<string, PhysicalDecisionCardRegistration>(),
  );
  const [version, setVersion] = useState(0);
  const [peeking, setPeeking] = useState(false);
  const [hoveredKey, setHoveredKey] = useState<string | null>(null);
  const [focusedKey, setFocusedKey] = useState<string | null>(null);
  const [selectedZoneId, setSelectedZoneId] = useState<string | null>(null);
  const [trayBounds, setTrayBounds] = useState<LivePhysicalDecisionTrayBounds | null>(
    null,
  );
  const [activeDrag, setActiveDrag] = useState<LivePhysicalDecisionDrag | null>(
    null,
  );
  const [zoneScrolls, setZoneScrolls] = useState<Record<string, number>>({});
  const zoneScrollsRef = useRef(zoneScrolls);
  zoneScrollsRef.current = zoneScrolls;
  const hoverKeyRef = useRef<string | null>(null);
  const focusKeyRef = useRef<string | null>(null);

  const readStageRect = () => {
    if (typeof window === "undefined") {
      return { left: 0, top: 0, width: 1280, height: 720 };
    }
    const rect = document
      .querySelector("[data-match-table]")
      ?.getBoundingClientRect();
    if (rect && rect.width >= 100 && rect.height >= 100) {
      return {
        left: rect.left,
        top: rect.top,
        width: rect.width,
        height: rect.height,
      };
    }
    return {
      left: 0,
      top: 0,
      width: window.innerWidth,
      height: window.innerHeight,
    };
  };
  const [stageRect, setStageRect] = useState(readStageRect);
  useEffect(() => {
    if (typeof window === "undefined") return;
    const sync = () => {
      const next = readStageRect();
      setStageRect((prev) =>
        Math.abs(prev.left - next.left) < 0.5 &&
        Math.abs(prev.top - next.top) < 0.5 &&
        Math.abs(prev.width - next.width) < 0.5 &&
        Math.abs(prev.height - next.height) < 0.5
          ? prev
          : next,
      );
    };
    sync();
    window.addEventListener("resize", sync);
    const table = document.querySelector("[data-match-table]");
    const ro =
      table && typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(sync)
        : null;
    if (table && ro) ro.observe(table);
    return () => {
      window.removeEventListener("resize", sync);
      ro?.disconnect();
    };
  }, [decisionId]);

  useEffect(() => {
    setPeeking(false);
    setHoveredKey(null);
    setFocusedKey(null);
    setSelectedZoneId(null);
    setTrayBounds(null);
    setActiveDrag(null);
    setZoneScrolls({});
    hoverKeyRef.current = null;
    focusKeyRef.current = null;
    sceneRef.current?.setDecisionHover(null);
    sceneRef.current?.setDecisionFocus(null);
    sceneRef.current?.setDecisionDrag(null);
  }, [decisionId, sceneRef]);

  const triggerSpecs = useMemo((): readonly StackAbilitySpecEntry[] => {
    void version;
    if (!decisionId) return [];
    const list: StackAbilitySpecEntry[] = [];
    for (const reg of registrationsRef.current.values()) {
      if (!reg.triggerSpec) continue;
      const spec = reg.triggerSpec;
      list.push({
        handle: reg.card.key,
        cacheKey: `decision-trigger:${reg.card.key}:${spec.name}:${spec.typeLine}:${spec.oracleText}:${spec.artUrl ?? ""}:${spec.frameAccent ?? ""}`,
        spec,
      });
    }
    return list;
  }, [decisionId, version]);

  const triggerFaceUrls = useStackAbilityFaces(triggerSpecs);
  const triggerCacheKeyByCardKey = useMemo(() => {
    const map = new Map<string, string>();
    for (const entry of triggerSpecs) {
      map.set(entry.handle, entry.cacheKey);
    }
    return map;
  }, [triggerSpecs]);

  const decisionTray = useMemo((): LivePhysicalDecisionTrayState | null => {
    void version;
    if (!decisionId) return null;
    if (registrationsRef.current.size === 0) {
      return {
        decisionId,
        peeking,
        originPileKey,
        zones: [],
        hoveredKey: null,
        focusedKey: null,
        selectedZoneId,
        draggedCard: null,
        bounds: trayBounds,
      };
    }
    const byZone = new Map<
      string,
      { label: string; order: number; entries: PhysicalDecisionCardRegistration[] }
    >();
    // Include explicitly registered empty zones (e.g. Scry Bottom starting at 0 cards)
    // so multi-zone layouts stay 1:1 aligned between 3D and DOM drop targets.
    for (const [id, meta] of zoneRegistryRef.current) {
      byZone.set(id, { label: meta.label, order: meta.order, entries: [] });
    }
    for (const reg of registrationsRef.current.values()) {
      let bucket = byZone.get(reg.zoneId);
      if (!bucket) {
        bucket = {
          label: reg.zoneLabel,
          order: ++zoneOrderSeqRef.current,
          entries: [],
        };
        byZone.set(reg.zoneId, bucket);
      }
      bucket.entries.push(reg);
    }
    const orderedBuckets = Array.from(byZone.entries()).sort(
      (a, b) => a[1].order - b[1].order,
    );
    const zones: LivePhysicalDecisionZone[] = [];
    for (const [id, bucket] of orderedBuckets) {
      bucket.entries.sort((a, b) => a.index - b.index);
      zones.push({
        id,
        label: bucket.label,
        scrollOffset: zoneScrolls[id] ?? 0,
        cards: bucket.entries.map((entry) => {
          const triggerCacheKey = triggerCacheKeyByCardKey.get(entry.card.key);
          const triggerUrl = triggerCacheKey
            ? triggerFaceUrls.get(triggerCacheKey)
            : undefined;
          if (!triggerUrl) return entry.card;
          return {
            ...entry.card,
            faceUrl: triggerUrl,
          };
        }),
      });
    }
    return {
      decisionId,
      peeking,
      originPileKey,
      zones,
      hoveredKey: hoverKeyRef.current,
      focusedKey,
      selectedZoneId,
      draggedCard: activeDrag,
      bounds: trayBounds,
    };
  }, [
    decisionId,
    peeking,
    originPileKey,
    version,
    zoneScrolls,
    triggerCacheKeyByCardKey,
    triggerFaceUrls,
    focusedKey,
    activeDrag,
    selectedZoneId,
    trayBounds,
  ]);

  const layout = useMemo((): PhysicalDecisionTrayLayout | null => {
    if (!decisionTray || decisionTray.zones.every((z) => z.cards.length === 0)) {
      return null;
    }
    return computeDecisionTrayLayout({
      zones: decisionTray.zones,
      viewportWidth: stageRect.width,
      viewportHeight: stageRect.height,
      hoveredKey,
      draggedCard: activeDrag,
      bounds: trayBounds,
    });
  }, [
    decisionTray,
    stageRect.width,
    stageRect.height,
    hoveredKey,
    activeDrag,
    trayBounds,
  ]);

  const hasPhysicalCards = Boolean(
    decisionTray && decisionTray.zones.some((z) => z.cards.length > 0),
  );

  const registerZone = useCallback((zoneId: string, label: string) => {
    const existing = zoneRegistryRef.current.get(zoneId);
    const order = existing?.order ?? ++zoneOrderSeqRef.current;
    const entry = { label, order };
    zoneRegistryRef.current.set(zoneId, entry);
    setVersion((v) => v + 1);
    return () => {
      if (zoneRegistryRef.current.get(zoneId) === entry) {
        zoneRegistryRef.current.delete(zoneId);
        setVersion((v) => v + 1);
      }
    };
  }, []);

  const registerCard = useCallback((entry: PhysicalDecisionCardRegistration) => {
    const regKey = `${entry.zoneId}::${entry.card.key}`;
    registrationsRef.current.set(regKey, entry);
    setVersion((v) => v + 1);
    return () => {
      const current = registrationsRef.current.get(regKey);
      if (current === entry) {
        registrationsRef.current.delete(regKey);
        setVersion((v) => v + 1);
      }
    };
  }, []);

  const setZoneScroll = useCallback((zoneId: string, offset: number) => {
    setZoneScrolls((prev) => {
      const next = Math.max(0, offset);
      if (Math.abs((prev[zoneId] ?? 0) - next) < 1e-4) return prev;
      return { ...prev, [zoneId]: next };
    });
  }, []);

  const getZoneScroll = useCallback((zoneId: string) => {
    return zoneScrollsRef.current[zoneId] ?? 0;
  }, []);

  const setPeekingStable = useCallback((next: boolean) => {
    setPeeking(next);
  }, []);

  const setHoverStable = useCallback(
    (key: string | null) => {
      if (hoverKeyRef.current === key) return;
      hoverKeyRef.current = key;
      setHoveredKey(key);
      sceneRef.current?.setDecisionHover(key);
    },
    [sceneRef],
  );

  const setFocusStable = useCallback(
    (key: string | null) => {
      if (focusKeyRef.current === key) return;
      focusKeyRef.current = key;
      setFocusedKey(key);
      sceneRef.current?.setDecisionFocus(key);
    },
    [sceneRef],
  );

  const setSelectedZoneStable = useCallback((zoneId: string | null) => {
    setSelectedZoneId((prev) => (prev === zoneId ? prev : zoneId));
  }, []);

  const setTrayBoundsStable = useCallback(
    (next: LivePhysicalDecisionTrayBounds | null) => {
      setTrayBounds((prev) => {
        if (!prev && !next) return prev;
        if (
          prev &&
          next &&
          Math.abs(prev.left - next.left) < 1 &&
          Math.abs(prev.top - next.top) < 1 &&
          Math.abs(prev.width - next.width) < 1 &&
          Math.abs(prev.height - next.height) < 1
        ) {
          return prev;
        }
        return next;
      });
    },
    [],
  );

  const setDragStable = useCallback(
    (drag: LivePhysicalDecisionDrag | null) => {
      setActiveDrag(drag);
      sceneRef.current?.setDecisionDrag(drag);
    },
    [sceneRef],
  );

  const contextValue = useMemo<PhysicalDecisionHostValue>(
    () => ({
      active: Boolean(decisionId),
      hasPhysicalCards,
      layout,
      stageOffset: { left: stageRect.left, top: stageRect.top },
      activeDragKey: activeDrag?.key ?? null,
      interaction,
      sceneRef,
      defaultDeck,
      originPileKey,
      registerZone,
      registerCard,
      setZoneScroll,
      getZoneScroll,
      setPeeking: setPeekingStable,
      setHover: setHoverStable,
      setFocus: setFocusStable,
      setSelectedZone: setSelectedZoneStable,
      setTrayBounds: setTrayBoundsStable,
      setDrag: setDragStable,
    }),
    [
      decisionId,
      hasPhysicalCards,
      layout,
      stageRect.left,
      stageRect.top,
      activeDrag?.key,
      interaction,
      sceneRef,
      defaultDeck,
      originPileKey,
      registerZone,
      registerCard,
      setZoneScroll,
      getZoneScroll,
      setPeekingStable,
      setHoverStable,
      setFocusStable,
      setSelectedZoneStable,
      setTrayBoundsStable,
      setDragStable,
    ],
  );

  return { contextValue, decisionTray };
}

export function PhysicalDecisionProvider({
  value,
  children,
}: {
  value: PhysicalDecisionHostValue;
  children: ReactNode;
}) {
  return (
    <PhysicalDecisionContext.Provider value={value}>
      {children}
    </PhysicalDecisionContext.Provider>
  );
}

type ActivePhysicalDrag = {
  pointerId: number;
  gripOffsetX: number;
  gripOffsetY: number;
  lastMoveMs: number;
  moved: boolean;
  sourceZoneId: string;
  target: HTMLElement | null;
  layoutDrop: { zoneId: string; index: number } | null;
  order?: {
    source: HTMLButtonElement;
    container: HTMLElement;
    slots: { key: string; x: number; y: number; node: HTMLElement }[];
    destination: number | null;
  };
};

/**
 * Physical 3D card drag, reorder, and zone-transfer hook for Scry, Surveil,
 * Ordering, Partition, and Search decisions.
 *
 * Moves the ACTUAL live 3D card actor in `live-match-scene.ts` via imperative
 * `setDecisionDrag(...)` — ZERO `cloneNode(true)` and ZERO DOM card cloning!
 */
export function usePhysicalCardMove(
  cardKey: string,
  move: PhysicalCardMove | undefined,
  click: () => void,
) {
  const host = usePhysicalDecisionHost();
  const localInteractionRef = useRef<CardInteractionController | null>(null);
  if (!host && !localInteractionRef.current) {
    localInteractionRef.current = new CardInteractionController();
  }
  const interaction = host?.interaction ?? localInteractionRef.current!;
  const dragRef = useRef<ActivePhysicalDrag | null>(null);
  const suppressClick = useRef(false);

  function clear(cancelled = true) {
    const current = dragRef.current;
    if (current) {
      interaction.endPointer(current.pointerId, cancelled);
    }
    if (current?.order) {
      current.order.source.removeAttribute("data-lifted");
      for (const { node } of current.order.slots) {
        node.removeAttribute("data-shifting");
        node.style.removeProperty("translate");
        node.style.removeProperty("--preview-order");
      }
    }
    current?.target?.removeAttribute("data-drop-target");
    dragRef.current = null;
    host?.setDrag(null);
  }

  const enabled = Boolean(move);
  useEffect(() => () => clear(true), [enabled]);

  if (!move) return { onClick: click };

  function track(event: ReactPointerEvent<HTMLButtonElement>) {
    const current = dragRef.current;
    if (!current || event.pointerId !== current.pointerId) return;
    const node = event.currentTarget;
    const nowMs = performance.now();
    const dtSec = Math.min(0.05, Math.max(1 / 120, (nowMs - current.lastMoveMs) / 1000));
    current.lastMoveMs = nowMs;
    const rect = node.getBoundingClientRect();
    const dragStep = interaction.handlePointerMove({
      pointerId: event.pointerId,
      clientX: event.clientX,
      clientY: event.clientY,
      dtSec,
      cardHalfWidthPx: Math.max(40, rect.width * 0.5),
    });
    if (!dragStep?.held) return;
    if (!current.moved) {
      current.moved = true;
      suppressClick.current = true;
      const container = node.closest<HTMLElement>("[data-card-zone]");
      if (move?.reorder && container && node.dataset.order !== undefined) {
        const members = container.querySelectorAll<HTMLElement>(
          "button[data-order]",
        );
        members.forEach((card) => card.setAttribute("data-shifting", ""));
        const slots = Array.from(members, (card) => {
          const box = card.getBoundingClientRect();
          return {
            key: card.dataset.order!,
            x: box.left + box.width / 2,
            y: box.top + box.height / 2,
            node: card,
          };
        });
        current.order = { container, source: node, slots, destination: null };
        node.setAttribute("data-lifted", "");
      }
    }

    const tableRect = document
      .querySelector("[data-match-table]")
      ?.getBoundingClientRect();
    const stageX = tableRect ? event.clientX - tableRect.left : event.clientX;
    const stageY = tableRect ? event.clientY - tableRect.top : event.clientY;

    const layoutDrop = host?.layout
      ? resolveDecisionDropTarget(host.layout, stageX, stageY, cardKey)
      : null;
    current.layoutDrop = layoutDrop;

    const hit = document.elementFromPoint(event.clientX, event.clientY);
    const order = current.order;
    let previewZoneId: string | null = null;
    let previewIndex: number | null = null;

    if (order) {
      const inSameContainer =
        order.container.contains(hit) ||
        layoutDrop?.zoneId === current.sourceZoneId;
      const next = inSameContainer
        ? orderedCardInsertion(
            order.slots,
            node.dataset.order!,
            event.clientX,
            event.clientY,
          )
        : null;
      const destination =
        next?.to ??
        (layoutDrop?.zoneId === current.sourceZoneId ? layoutDrop.index : null);
      previewZoneId = destination !== null ? current.sourceZoneId : null;
      previewIndex = destination;
      if (destination !== order.destination) {
        order.destination = destination;
        for (const slot of order.slots) {
          const place = next?.positions?.get(slot.key) ?? slot;
          const index = Number(slot.key);
          slot.node.style.setProperty(
            "--preview-order",
            `"${(next?.previewIndex(index) ?? index) + 1}"`,
          );
          if (slot.node === node) continue;
          slot.node.style.translate = `${place.x - slot.x}px ${place.y - slot.y}px`;
        }
      }
      if (inSameContainer) {
        current.target?.removeAttribute("data-drop-target");
        current.target = null;
        host?.setDrag({
          key: cardKey,
          sourceZoneId: current.sourceZoneId,
          stageX,
          stageY,
          gripOffsetX: current.gripOffsetX,
          gripOffsetY: current.gripOffsetY,
          previewZoneId,
          previewIndex,
        });
        return;
      }
    }

    const scopeRoot = node.closest("dialog, [data-decision-stage]");
    const target = hit?.closest<HTMLElement>("[data-order], [data-card-zone]");
    const targetZone =
      target?.closest<HTMLElement>("[data-card-zone]")?.dataset.cardZone ??
      layoutDrop?.zoneId;
    const sameZone = targetZone === current.sourceZoneId;
    const valid =
      Boolean(targetZone) &&
      target !== node &&
      (!target || !scopeRoot || scopeRoot.contains(target)) &&
      (sameZone
        ? Boolean(
            move?.reorder &&
              (target?.dataset.order !== undefined || layoutDrop !== null),
          )
        : Boolean(move?.transfer));
    current.target?.removeAttribute("data-drop-target");
    current.target = valid && target ? target : null;
    current.target?.setAttribute("data-drop-target", "");

    host?.setDrag({
      key: cardKey,
      sourceZoneId: current.sourceZoneId,
      stageX,
      stageY,
      gripOffsetX: current.gripOffsetX,
      gripOffsetY: current.gripOffsetY,
      previewZoneId: valid ? (targetZone ?? null) : null,
      previewIndex: valid
        ? target?.dataset.order !== undefined
          ? Number(target.dataset.order)
          : (layoutDrop?.index ?? null)
        : null,
    });
  }

  return {
    "data-movable": true,
    "aria-keyshortcuts": move.reorder ? "ArrowLeft ArrowRight" : undefined,
    onDragStart: (event: React.DragEvent) => event.preventDefault(),
    onPointerDown(event: ReactPointerEvent<HTMLButtonElement>) {
      if (!event.isPrimary || event.button !== 0) return;
      clear(true);
      suppressClick.current = false;
      const decision = interaction.beginPointerDown({
        targetKind: "card",
        visualId: cardKey,
        pointerId: event.pointerId,
        pointerType: event.pointerType,
        clientX: event.clientX,
        clientY: event.clientY,
        thresholdPx: 6,
        holdDelayMs: Number.POSITIVE_INFINITY,
      });
      if (
        !decision.allowCardClick &&
        decision.owner !== "mandatory-decision" &&
        decision.owner !== "ordinary-card"
      ) {
        interaction.endPointer(event.pointerId, true);
        return;
      }
      const rect = event.currentTarget.getBoundingClientRect();
      const sourceZoneId =
        event.currentTarget.closest<HTMLElement>("[data-card-zone]")?.dataset
          .cardZone ?? "default";
      dragRef.current = {
        pointerId: event.pointerId,
        gripOffsetX: event.clientX - (rect.left + rect.width / 2),
        gripOffsetY: event.clientY - (rect.top + rect.height / 2),
        lastMoveMs: performance.now(),
        moved: false,
        sourceZoneId,
        target: null,
        layoutDrop: null,
      };
      try {
        event.currentTarget.setPointerCapture(event.pointerId);
      } catch {
        // Synthetic pointer events in tests may not have an active pointerId.
      }
    },
    onPointerMove: track,
    onPointerUp(event: ReactPointerEvent<HTMLButtonElement>) {
      if (dragRef.current?.pointerId !== event.pointerId) return;
      track(event);
      const target = dragRef.current.target;
      const layoutDrop = dragRef.current.layoutDrop;
      const destination = dragRef.current.order?.destination;
      const sourceZoneId = dragRef.current.sourceZoneId;
      clear(false);
      if (destination != null) {
        move.reorder?.(destination);
        return;
      }
      if (target) {
        const zone =
          target.closest<HTMLElement>("[data-card-zone]")?.dataset.cardZone;
        const to = target.dataset.order;
        if (zone && zone !== sourceZoneId) {
          move.transfer?.(zone, to === undefined ? undefined : Number(to));
          return;
        }
        if (to !== undefined) {
          move.reorder?.(Number(to));
          return;
        }
      }
      if (layoutDrop) {
        if (layoutDrop.zoneId !== sourceZoneId) {
          move.transfer?.(layoutDrop.zoneId, layoutDrop.index);
        } else {
          move.reorder?.(layoutDrop.index);
        }
      }
    },
    onLostPointerCapture: () => clear(true),
    onPointerCancel: () => clear(true),
    onKeyDown(event: ReactKeyboardEvent<HTMLButtonElement>) {
      if (event.key === "Escape" && dragRef.current) {
        event.preventDefault();
        event.stopPropagation();
        suppressClick.current = true;
        clear(true);
        return;
      }
      const position = event.currentTarget.dataset.order;
      if (
        !move.reorder ||
        position === undefined ||
        !["ArrowLeft", "ArrowRight"].includes(event.key)
      ) {
        return;
      }
      event.preventDefault();
      move.reorder(Number(position) + (event.key === "ArrowLeft" ? -1 : 1));
    },
    onClick(event: ReactMouseEvent<HTMLButtonElement>) {
      const keyboard = event.detail === 0;
      if (
        (keyboard || !suppressClick.current) &&
        interaction.shouldAcceptCardClick(cardKey, keyboard)
      ) {
        click();
      }
      suppressClick.current = false;
    },
  };
}
