import { useEffect, useId, useRef, type ReactElement } from "react";
import { X } from "@spellwake/ui/icons";
import { ActionButton } from "@spellwake/ui";
import * as s from "./cards.css";

/**
 * The filter panel over the inspector. It applies as it changes, so it has no
 * Apply or Cancel: X, Escape or a press outside it closes it and keeps them.
 */
export function FilterPanel({
  children,
  onClose,
  onReset,
}: {
  children: ReactElement;
  onClose: () => void;
  onReset: () => void;
}): ReactElement {
  const panel = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const close = useRef(onClose);
  close.current = onClose;
  // Focus starts on the panel's heading once, when it opens.
  useEffect(() => {
    panel.current?.querySelector<HTMLElement>("h2")?.focus();
  }, []);
  useEffect(() => {
    const onClose = () => close.current();
    const isNestedMenuOpen = () =>
      Boolean(
        document.querySelector(
          '[data-radix-popper-content-wrapper], [data-radix-select-viewport], [role="listbox"]',
        ),
      );
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !isNestedMenuOpen()) onClose();
    };
    const onPress = (event: PointerEvent) => {
      // If any Radix Select / Popover / Listbox is currently open, this press
      // is interacting with or dismissing that menu (Radix mounts a full-screen
      // dismiss layer outside `panel`), so never close FilterPanel on the same press.
      if (isNestedMenuOpen()) return;
      const target = event.target as Element | null;
      if (
        target &&
        target.isConnected &&
        !panel.current?.contains(target) &&
        !target.closest("[aria-haspopup=dialog]")
      )
        onClose();
    };
    // Capture phase ensures we see any open Radix Select / Popover BEFORE
    // Radix's own dismiss listener unmounts it on the same pointerdown/Escape.
    document.addEventListener("keydown", onKey, true);
    document.addEventListener("pointerdown", onPress, true);
    return () => {
      document.removeEventListener("keydown", onKey, true);
      document.removeEventListener("pointerdown", onPress, true);
    };
  }, []);
  return (
    <div
      ref={panel}
      className={s.panel}
      role="dialog"
      aria-modal="false"
      aria-labelledby={titleId}
    >
      <div className={s.panelHead}>
        <h2 className={s.panelTitle} id={titleId} tabIndex={-1}>
          Filters
        </h2>
        <button
          type="button"
          className={s.close}
          aria-label="Close filters"
          onClick={onClose}
        >
          <X aria-hidden="true" />
        </button>
      </div>
      <div className={s.panelScroll}>{children}</div>
      <div className={s.panelFoot}>
        <ActionButton
          treatment="compact-form"
          emphasis="tertiary"
          onClick={onReset}
        >
          Reset filters
        </ActionButton>
      </div>
    </div>
  );
}
