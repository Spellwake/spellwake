import { useEffect, useRef, type ReactElement } from "react";
import {
  Toaster as SonnerToaster,
  toast,
  type ToasterProps,
} from "sonner";
import * as s from "./toaster.css";

export { toast };
export type SpellwakeToasterProps = Omit<ToasterProps, "theme" | "toastOptions">;

/**
 * Spellwake's standardized toast host built on Sonner with frosted
 * smoked-obsidian glass styling, dynamic stacking, and swipe-to-dismiss.
 * Hosted inside a manual top-layer popover so toasts always surface above
 * native `<dialog>` modals opened with `.showModal()`.
 */
export function Toaster(props: SpellwakeToasterProps): ReactElement {
  const hostRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const host = hostRef.current;
    if (!host || typeof host.showPopover !== "function") return;

    const promote = () => {
      try {
        if (host.matches(":popover-open")) {
          host.hidePopover();
        }
        host.showPopover();
      } catch {
        // Ignore if disconnected or unsupported in an older engine.
      }
    };

    promote();

    // Re-promote to the top of the browser top layer whenever a new toast
    // arrives or a native `<dialog>` opens so toasts always stay visible above modals.
    const toastObserver = new MutationObserver(() => promote());
    toastObserver.observe(host, { childList: true, subtree: true });

    const dialogObserver = new MutationObserver((records) => {
      for (const record of records) {
        if (
          record.type === "attributes" &&
          record.target instanceof HTMLDialogElement &&
          record.target.open
        ) {
          promote();
          return;
        }
        if (record.type === "childList") {
          for (const node of record.addedNodes) {
            if (
              node instanceof HTMLDialogElement ||
              (node instanceof HTMLElement && node.querySelector("dialog[open]"))
            ) {
              promote();
              return;
            }
          }
        }
      }
    });
    dialogObserver.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["open"],
    });

    return () => {
      toastObserver.disconnect();
      dialogObserver.disconnect();
      try {
        if (host.matches(":popover-open")) host.hidePopover();
      } catch {
        // Ignore cleanup errors.
      }
    };
  }, []);

  return (
    <div ref={hostRef} popover="manual" className={s.topLayerHost}>
      <SonnerToaster
        theme="dark"
        position="bottom-right"
        gap={10}
        duration={4200}
        closeButton
        className={s.toaster}
        toastOptions={{
          unstyled: true,
          classNames: {
            toast: s.toast,
            title: s.title,
            description: s.description,
            success: s.success,
            warning: s.warning,
            error: s.error,
            closeButton: s.closeButton,
          },
        }}
        {...props}
      />
    </div>
  );
}
