import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import type {
  CardInteractionController,
  LiveMatchSceneHandle,
  PointerTargetKind,
} from "@spellwake/game-scene";
import type { FixedTableSlot, TableView } from "../../match/table-model";
import { pulledSeat } from "../../match/table-navigation";

type DragOffset = { originX: number; originY: number; dx: number; dy: number };

interface GestureOptions {
  view: TableView;
  viewer: string;
  slots: readonly FixedTableSlot[];
  scene: LiveMatchSceneHandle | null;
  interaction?: CardInteractionController | undefined;
  disabled: boolean;
  onChangeView?: ((view: TableView) => void) | undefined;
  onLanding?: ((seatId: string | null) => void) | undefined;
}

function classifyTablePointerTarget(target: EventTarget | null): PointerTargetKind {
  if (!(target instanceof Element)) return "ui-control";
  if (target.closest("[data-pile]") || target.closest("[data-physical-pile]")) return "pile";
  if (
    target.closest("[data-board-card]") ||
    target.closest('[data-zone="hand"]') ||
    target.closest('[data-zone="command"]') ||
    target.closest('[data-zone="exile"]') ||
    target.closest("[data-physical-inspect-card]") ||
    target.closest("[data-opening-card]") ||
    target.closest("[data-card-zone]")
  ) {
    return "card";
  }
  if (target.closest("canvas")) return "table";
  return "ui-control";
}

/** Only bare table space owns camera navigation (priority 6). Cards, piles,
 * HUD, active drags, and inspections never let table panning capture clicks. */
export function useTableGestures(
  root: RefObject<HTMLDivElement | null>,
  options: GestureOptions,
): DragOffset | null {
  const latest = useRef(options);
  const lastSeat = useRef(options.viewer);
  const [offset, setOffset] = useState<DragOffset | null>(null);
  const { view, viewer, disabled, scene } = options;
  const subject = view.kind === "seat" ? view.seatId : null;
  useLayoutEffect(() => {
    latest.current = options;
    if (subject) lastSeat.current = subject;
  });

  useEffect(() => {
    const el = root.current;
    if (!el || !scene || disabled) return;
    let pull: {
      id: number;
      x: number;
      y: number;
      moved: boolean;
      landing: string | null;
      slots: readonly FixedTableSlot[];
    } | null = null;
    let suppressClick = false;
    const local = (e: MouseEvent) => {
      const rect = el.getBoundingClientRect();
      return {
        x: e.clientX - rect.left,
        y: e.clientY - rect.top,
        span: Math.min(rect.width, rect.height),
      };
    };
    const seatUnder = (x: number, y: number) => scene.seatAt(x, y);
    const reset = () => {
      if (!pull) return;
      const id = pull.id;
      pull = null;
      latest.current.interaction?.endPointer(id, true);
      if (el.hasPointerCapture(id)) el.releasePointerCapture(id);
      setOffset(null);
      latest.current.onLanding?.(null);
    };
    const down = (e: PointerEvent) => {
      if (
        !e.isPrimary ||
        e.button !== 0 ||
        pull ||
        !latest.current.onChangeView
      )
        return;
      suppressClick = false;
      const targetKind = classifyTablePointerTarget(e.target);
      const controller = latest.current.interaction;
      if (controller) {
        const decision = controller.arbitrate("pointerdown", targetKind);
        // Priority 6 (table camera) may NEVER capture a pointer that started on
        // a battlefield/hand card, pile, UI control, or while higher-priority
        // interactions (decisions, drags, inspection) are active.
        if (!decision.allowTableCamera || targetKind !== "table") return;
      } else if (targetKind !== "table") {
        return;
      }
      const { x, y } = local(e);
      controller?.beginPointerDown({
        targetKind: "table",
        pointerId: e.pointerId,
        pointerType: e.pointerType,
        clientX: e.clientX,
        clientY: e.clientY,
      });
      pull = {
        id: e.pointerId,
        x,
        y,
        moved: false,
        landing: null,
        slots: latest.current.slots,
      };
    };
    const move = (e: PointerEvent) => {
      if (!pull || pull.id !== e.pointerId) return;
      const { x, y, span } = local(e);
      const dx = x - pull.x,
        dy = y - pull.y;
      if (!pull.moved) {
        if (Math.hypot(dx, dy) < 6) return;
        pull.moved = true;
        el.setPointerCapture(e.pointerId);
        suppressClick = true;
      }
      const next = subject
        ? pulledSeat(pull.slots, subject, dx, dy, span, pull.landing)
        : Math.hypot(dx, dy) >= Math.max(44, Math.min(115, span * 0.118))
          ? seatUnder(x, y)
          : null;
      if (next !== pull.landing) {
        pull.landing = next;
        latest.current.onLanding?.(next === subject ? null : next);
      }
      if (subject) setOffset({ dx, dy, originX: pull.x, originY: pull.y });
    };
    const up = (e: PointerEvent) => {
      if (!pull || pull.id !== e.pointerId) return;
      const { x, y } = local(e);
      const { moved, landing } = pull;
      const direct =
        !e.defaultPrevented &&
        !moved &&
        !subject &&
        e.target instanceof HTMLCanvasElement;
      const target = direct ? seatUnder(x, y) : landing;
      reset();
      if (target && target !== subject)
        latest.current.onChangeView?.({ kind: "seat", seatId: target });
    };
    const cancel = (e: PointerEvent) => {
      if (e.pointerId === pull?.id) reset();
    };
    const escape = (e: KeyboardEvent) => {
      if (pull && e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        suppressClick = true;
        reset();
      }
    };
    const click = (e: MouseEvent) => {
      if (suppressClick && e.detail !== 0) {
        suppressClick = false;
        e.preventDefault();
        e.stopPropagation();
      }
    };
    const wheel = (e: WheelEvent) => {
      if (
        e.ctrlKey ||
        e.metaKey ||
        !e.deltaY ||
        pull ||
        !latest.current.onChangeView ||
        Math.abs(e.deltaX) > Math.abs(e.deltaY)
      )
        return;
      const controller = latest.current.interaction;
      if (controller && !controller.arbitrate("wheel", "table").allowTableCamera) {
        return;
      }
      e.preventDefault();
      if (e.deltaY > 0 && subject)
        latest.current.onChangeView({ kind: "overview" });
      if (e.deltaY < 0 && !subject) {
        const { x, y } = local(e);
        const fallback = latest.current.slots.some(
          (s) => s.seatId === lastSeat.current,
        )
          ? lastSeat.current
          : viewer;
        latest.current.onChangeView({
          kind: "seat",
          seatId: seatUnder(x, y) ?? fallback,
        });
      }
    };
    el.addEventListener("pointerdown", down, true);
    el.addEventListener("click", click, true);
    el.addEventListener("wheel", wheel, { passive: false });
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("blur", reset);
    window.addEventListener("resize", reset);
    window.addEventListener("keydown", escape, true);
    return () => {
      reset();
      el.removeEventListener("pointerdown", down, true);
      el.removeEventListener("click", click, true);
      el.removeEventListener("wheel", wheel);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("blur", reset);
      window.removeEventListener("resize", reset);
      window.removeEventListener("keydown", escape, true);
    };
  }, [root, subject, viewer, disabled, scene]);
  return offset;
}
