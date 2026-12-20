import {
  useEffect,
  useRef,
  type PointerEvent,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import { orderedCardInsertion } from "../../match/card-order";

export type CardMove = {
  reorder?: ((to: number) => void) | undefined;
  transfer?: ((zone: string, to: number | undefined) => void) | undefined;
};

type Drag = {
  id: number;
  x: number;
  y: number;
  preview?: HTMLElement;
  target?: HTMLElement | null;
  order?: {
    source: HTMLButtonElement;
    container: HTMLElement;
    slots: { key: string; x: number; y: number; node: HTMLElement }[];
    destination: number | null;
  };
};

/** The proxy stays in the modal top layer, outside either pile's scroll clip. */
export function useCardMove(move: CardMove | undefined, click: () => void) {
  const drag = useRef<Drag | null>(null);
  const suppress = useRef(false);
  function clear() {
    const current = drag.current;
    current?.preview?.remove();
    if (current?.order) {
      current.order.source.removeAttribute("data-lifted");
      for (const { node } of current.order.slots) {
        node.removeAttribute("data-shifting");
        node.style.removeProperty("translate");
        node.style.removeProperty("--preview-order");
      }
    }
    current?.target?.removeAttribute("data-drop-target");
    drag.current = null;
  }
  const enabled = !!move;
  useEffect(() => clear, [enabled]);
  if (!move) return { onClick: click };

  function track(event: PointerEvent<HTMLButtonElement>) {
    const current = drag.current;
    if (!current || event.pointerId !== current.id) return;
    const node = event.currentTarget;
    const dialog = node.closest("dialog");
    if (!dialog) return;
    const dx = event.clientX - current.x;
    const dy = event.clientY - current.y;
    if (!current.preview) {
      if (Math.hypot(dx, dy) < 6) return;
      suppress.current = true;
      const rect = node.getBoundingClientRect();
      const preview = node.cloneNode(true) as HTMLButtonElement;
      preview.removeAttribute("data-order");
      const container = node.closest<HTMLElement>("[data-card-zone]");
      if (move?.reorder && container && node.dataset.order !== undefined) {
        const members = container.querySelectorAll<HTMLElement>("button[data-order]");
        members.forEach((card) => card.setAttribute("data-shifting", ""));
        const slots = Array.from(members, (card) => {
          const box = card.getBoundingClientRect();
          return { key: card.dataset.order!, x: box.left + box.width / 2, y: box.top + box.height / 2, node: card };
        });
        current.order = { container, source: node, slots, destination: null };
        node.setAttribute("data-lifted", "");
      }
      preview.setAttribute("aria-hidden", "true");
      preview.inert = true;
      preview.style.cssText = `position:fixed;pointer-events:none;left:${rect.left}px;top:${rect.top}px;width:${rect.width}px;height:${rect.height}px;z-index:5;opacity:.88`;
      dialog.append(preview);
      current.preview = preview;
    }
    current.preview.style.translate = `${dx}px ${dy}px`;
    const hit = document.elementFromPoint(event.clientX, event.clientY);
    const order = current.order;
    if (order) {
      const next = order.container.contains(hit)
        ? orderedCardInsertion(order.slots, node.dataset.order!, event.clientX, event.clientY)
        : null;
      const destination = next?.to ?? null;
      if (destination !== order.destination) {
        order.destination = destination;
        for (const slot of order.slots) {
          const place = next?.positions?.get(slot.key) ?? slot;
          const face = slot.node === node ? current.preview : slot.node;
          const index = Number(slot.key);
          face.style.setProperty("--preview-order", `"${(next?.previewIndex(index) ?? index) + 1}"`);
          if (slot.node === node) continue;
          slot.node.style.translate = `${place.x - slot.x}px ${place.y - slot.y}px`;
        }
      }
      if (order.container.contains(hit)) {
        current.target?.removeAttribute("data-drop-target");
        current.target = null;
        return;
      }
    }
    const target = hit?.closest<HTMLElement>("[data-order], [data-card-zone]");
    const zone =
      target?.closest<HTMLElement>("[data-card-zone]")?.dataset.cardZone;
    const same =
      zone === node.closest<HTMLElement>("[data-card-zone]")?.dataset.cardZone;
    const valid =
      target &&
      target !== node &&
      dialog.contains(target) &&
      (same
        ? move?.reorder && target.dataset.order !== undefined
        : move?.transfer);
    current.target?.removeAttribute("data-drop-target");
    current.target = valid ? target : null;
    current.target?.setAttribute("data-drop-target", "");
  }

  return {
    "data-movable": true,
    "aria-keyshortcuts": move.reorder ? "ArrowLeft ArrowRight" : undefined,
    onDragStart: (event: React.DragEvent) => event.preventDefault(),
    onPointerDown(event: PointerEvent<HTMLButtonElement>) {
      if (!event.isPrimary || event.button !== 0) return;
      clear();
      suppress.current = false;
      drag.current = {
        id: event.pointerId,
        x: event.clientX,
        y: event.clientY,
      };
      event.currentTarget.setPointerCapture(event.pointerId);
    },
    onPointerMove: track,
    onPointerUp(event: PointerEvent<HTMLButtonElement>) {
      if (drag.current?.id !== event.pointerId) return;
      track(event);
      const target = drag.current.target;
      const destination = drag.current.order?.destination;
      clear();
      if (destination != null) {
        move.reorder?.(destination);
        return;
      }
      if (!target) return;
      const zone =
        target.closest<HTMLElement>("[data-card-zone]")?.dataset.cardZone;
      const to = target.dataset.order;
      if (
        zone &&
        zone !==
          event.currentTarget.closest<HTMLElement>("[data-card-zone]")?.dataset
            .cardZone
      ) {
        move.transfer?.(zone, to === undefined ? undefined : Number(to));
      } else if (to !== undefined) move.reorder?.(Number(to));
    },
    onLostPointerCapture: clear,
    onPointerCancel: clear,
    onKeyDown(event: KeyboardEvent<HTMLButtonElement>) {
      if (event.key === "Escape" && drag.current) {
        event.preventDefault();
        event.stopPropagation();
        suppress.current = true;
        clear();
        return;
      }
      const position = event.currentTarget.dataset.order;
      if (
        !move.reorder ||
        position === undefined ||
        !["ArrowLeft", "ArrowRight"].includes(event.key)
      )
        return;
      event.preventDefault();
      move.reorder(Number(position) + (event.key === "ArrowLeft" ? -1 : 1));
    },
    onClick(event: MouseEvent<HTMLButtonElement>) {
      if (!event.detail || !suppress.current) click();
      suppress.current = false;
    },
  };
}
