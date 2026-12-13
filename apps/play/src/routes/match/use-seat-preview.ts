import {
  useCallback,
  useEffect,
  useRef,
  type MouseEvent,
  type PointerEvent,
} from "react";
import { CAMERA_PEEK_HOLD_MS } from "../../match/controls";
import type { TableView } from "../../match/table-model";

/** Hold the existing player buttons to look around without committing a camera change. */
export function useSeatPreview(
  onPreview: (view: TableView | null) => void,
  disabled: boolean,
) {
  const press = useRef<{
    id: number;
    timer: number;
    held: boolean;
    view: TableView;
  } | null>(null);
  const skipClick = useRef(false);
  const finish = useCallback(() => {
    const current = press.current;
    if (!current) return;
    window.clearTimeout(current.timer);
    press.current = null;
    if (current.held) onPreview(null);
  }, [onPreview]);

  useEffect(() => {
    if (disabled) {
      finish();
      return;
    }
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || !press.current) return;
      event.preventDefault();
      event.stopPropagation();
      skipClick.current = true;
      finish();
    };
    window.addEventListener("blur", finish);
    window.addEventListener("keydown", escape, true);
    return () => {
      window.removeEventListener("blur", finish);
      window.removeEventListener("keydown", escape, true);
      finish();
    };
  }, [disabled, finish]);

  return (view: TableView, activate: () => void) => ({
    onPointerDown(event: PointerEvent<HTMLButtonElement>) {
      if (event.button !== 0 || !event.isPrimary) return;
      skipClick.current = false;
      if (disabled) return;
      const id = event.pointerId;
      event.currentTarget.setPointerCapture(id);
      const timer = window.setTimeout(() => {
        const current = press.current;
        if (!current || current.id !== id) return;
        current.held = true;
        skipClick.current = true;
        onPreview(current.view);
      }, CAMERA_PEEK_HOLD_MS);
      press.current = { id, timer, held: false, view };
    },
    onPointerMove(event: PointerEvent<HTMLButtonElement>) {
      const current = press.current;
      if (
        !current?.held ||
        current.id !== event.pointerId ||
        current.view.kind !== "seat"
      )
        return;
      const target = document
        .elementFromPoint(event.clientX, event.clientY)
        ?.closest<HTMLButtonElement>("[data-camera-seat]");
      const seatId = target?.dataset.cameraSeat;
      if (!seatId || target?.disabled || seatId === current.view.seatId) return;
      current.view = { kind: "seat", seatId };
      onPreview(current.view);
    },
    onPointerUp(event: PointerEvent<HTMLButtonElement>) {
      if (event.pointerId === press.current?.id) finish();
    },
    onLostPointerCapture(event: PointerEvent<HTMLButtonElement>) {
      if (event.pointerId === press.current?.id) finish();
    },
    onClick(event: MouseEvent<HTMLButtonElement>) {
      if (event.detail === 0 || !skipClick.current) activate();
      skipClick.current = false;
    },
  });
}
