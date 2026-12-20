import {
  inferEventCode,
  matchActionBinding,
  type GamepadButtonCode,
  type MatchControlActionId,
  type MatchControlsConfig,
} from "./controls";
export interface KeyboardEventLike {
  readonly key: string;
  readonly code?: string;
  readonly ctrlKey: boolean;
  readonly shiftKey: boolean;
  readonly altKey: boolean;
  readonly metaKey: boolean;
  readonly repeat?: boolean;
  readonly target?:
    | EventTarget
    | {
        readonly tagName?: string;
        readonly type?: string;
        readonly isContentEditable?: boolean;
        readonly closest?: (selector: string) => unknown;
      }
    | null;
}

const INTERACTIVE_SELECTOR =
  'button, a, [role="button"], [role="link"], [role="menuitem"], [role="option"], [role="tab"], [role="checkbox"], [role="radio"], [role="switch"], [role="slider"], [role="combobox"], [role="listbox"], [role="log"]';

export function isEditableTarget(target: KeyboardEventLike["target"]): boolean {
  if (!target || typeof target !== "object") return false;
  const candidate = target as {
    readonly tagName?: unknown;
    readonly isContentEditable?: unknown;
  };
  if (candidate.isContentEditable === true) return true;
  const tag =
    typeof candidate.tagName === "string"
      ? candidate.tagName.toUpperCase()
      : "";
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";
}

export function isInteractiveTarget(
  target: KeyboardEventLike["target"],
): boolean {
  if (!target || typeof target !== "object") return false;
  const candidate = target as {
    readonly tagName?: unknown;
    readonly closest?: unknown;
  };
  const tag =
    typeof candidate.tagName === "string"
      ? candidate.tagName.toUpperCase()
      : "";
  if (tag === "BUTTON" || tag === "A") return true;
  if (typeof candidate.closest === "function") {
    return Boolean(
      (candidate.closest as (selector: string) => unknown)(
        INTERACTIVE_SELECTOR,
      ),
    );
  }
  return false;
}

export function resolveControlKey<T extends MatchControlActionId>(
  controls: MatchControlsConfig,
  actions: readonly T[],
  event: KeyboardEventLike,
): T | null {
  if (event.repeat) return null;
  // Segmented choices focus native radios. Keep their navigation keys native
  // while allowing the same undo binding as the action rail.
  const focused = event.target as { tagName?: string; type?: string } | null;
  if (focused?.tagName === "INPUT" && focused.type === "radio") {
    return actions.find(id => id === "undo_mana" && matchActionBinding(event, controls.bindings[id])) ?? null;
  }
  if (isEditableTarget(event.target)) return null;
  const code = inferEventCode(event);
  if (
    (code === "Space" || code === "Enter") &&
    isInteractiveTarget(event.target)
  )
    return null;
  return (
    actions.find((id) => matchActionBinding(event, controls.bindings[id])) ??
    null
  );
}

/** Wait for a bare Ctrl chord to finish. Ctrl+another key must never also trigger Ctrl. */
export function listenForControlKeys(
  dispatch: (event: KeyboardEventLike) => boolean,
): () => void {
  let ctrl: boolean | null = null;
  const reset = () => {
    ctrl = null;
  };
  const observe = (event: KeyboardEvent) => {
    if (event.repeat) return;
    if (
      event.key === "Control" &&
      !event.altKey &&
      !event.metaKey &&
      !event.isComposing &&
      !isEditableTarget(event.target)
    ) {
      ctrl = event.shiftKey;
    } else if (ctrl !== null && event.key === "Shift") {
      ctrl = true;
    } else {
      reset();
    }
  };
  const down = (event: KeyboardEvent) => {
    if (
      event.defaultPrevented ||
      event.isComposing ||
      event.repeat ||
      event.key === "Control" ||
      event.key === "Shift"
    )
      return;
    if (dispatch(event)) event.preventDefault();
  };
  const up = (event: KeyboardEvent) => {
    if (event.key !== "Control" || ctrl === null) return;
    const shiftKey = ctrl;
    reset();
    if (
      event.defaultPrevented ||
      event.altKey ||
      event.metaKey ||
      event.isComposing
    )
      return;
    if (
      dispatch({
        key: "Control",
        code: event.code,
        ctrlKey: false,
        shiftKey,
        altKey: false,
        metaKey: false,
        target: event.target,
      })
    )
      event.preventDefault();
  };
  window.addEventListener("keydown", observe, true);
  window.addEventListener("keydown", down);
  window.addEventListener("keyup", up);
  window.addEventListener("blur", reset);
  return () => {
    window.removeEventListener("keydown", observe, true);
    window.removeEventListener("keydown", down);
    window.removeEventListener("keyup", up);
    window.removeEventListener("blur", reset);
  };
}

type Buttons = ReadonlySet<GamepadButtonCode>;

/** Per controller. A button used as a modifier fires alone only on a clean release. */
export class ControlButtons {
  private previous: Buttons = new Set();
  private pending = new Set<GamepadButtonCode>();
  private blocked = new Set<GamepadButtonCode>();
  private scope: readonly MatchControlActionId[] | null = null;

  suppress(pressed: Buttons) {
    this.previous = pressed;
    this.blocked = new Set(pressed);
    this.pending.clear();
  }

  read<T extends MatchControlActionId>(
    pressed: Buttons,
    controls: MatchControlsConfig,
    actions: readonly T[],
  ): T | null {
    if (this.scope !== actions) {
      this.pending.clear();
      this.scope = actions;
    }
    const previous = this.previous;
    this.previous = pressed;
    for (const button of this.blocked)
      if (!pressed.has(button)) this.blocked.delete(button);
    const fresh = (button: GamepadButtonCode) =>
      pressed.has(button) && !previous.has(button);
    let single: T | null = null;
    let chord: T | null = null;
    for (const id of actions) {
      const binding = controls.bindings[id].gamepad;
      if (!binding) continue;
      const { button, modifier } = binding;
      if (modifier) {
        if (
          fresh(button) &&
          pressed.has(modifier) &&
          !this.blocked.has(modifier)
        ) {
          chord ??= id;
        }
      } else if (fresh(button)) {
        if (
          actions.some(
            (other) => controls.bindings[other].gamepad?.modifier === button,
          )
        ) {
          this.pending.add(button);
        } else single ??= id;
      } else if (!pressed.has(button) && this.pending.delete(button)) {
        single ??= id;
      }
    }
    if (chord) this.pending.clear();
    return chord ?? single;
  }
}

export function isDirectionBound(
  pressed: Buttons,
  controls: MatchControlsConfig,
  actions: readonly MatchControlActionId[],
) {
  return actions.some((id) => {
    const binding = controls.bindings[id].gamepad;
    return (
      binding &&
      binding.button.startsWith("dpad_") &&
      pressed.has(binding.button) &&
      (!binding.modifier || pressed.has(binding.modifier))
    );
  });
}
