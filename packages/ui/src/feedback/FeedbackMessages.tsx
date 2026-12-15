// TODO(legacy-ui): Legacy feedback component — migrate remaining callers to Sonner toast and delete this component.
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type RefObject,
} from "react";
import { AnimatePresence, motion, useIsPresent } from "motion/react";
import { CircleCheck, CircleAlert, X } from "../icons";
import { toast as sonnerToast } from "sonner";
import { controlMotion } from "../control-motion";
import { useAllowsControlMotion } from "../useAllowsControlMotion";
import * as s from "./feedback.css";

export interface FeedbackItem {
  id: string;
  text: string;
  tone?: "neutral" | "success" | "warning";
  onDismiss?: () => void;
}
export interface FeedbackMessagesProps {
  label: string;
  items: readonly FeedbackItem[];
  presentation?: "toast" | "inline";
  returnFocusRef?: RefObject<HTMLElement | null>;
}
function Message({
  item,
  presentation,
  dismiss,
}: {
  item: FeedbackItem;
  presentation: NonNullable<FeedbackMessagesProps["presentation"]>;
  dismiss: (button: HTMLButtonElement) => void;
}) {
  const animate = useAllowsControlMotion(),
    present = useIsPresent(),
    toast = presentation === "toast";
  const Icon =
    item.tone === "success"
      ? CircleCheck
      : item.tone === "warning"
        ? CircleAlert
        : null;
  const classes = toast
    ? [
        s.toast,
        item.tone === "success"
          ? s.success
          : item.tone === "warning"
            ? s.warning
            : "",
        item.onDismiss ? s.dismissible : "",
      ]
    : [s.quiet, s.inline];
  return (
    <motion.div
      className={[s.message, ...classes].join(" ")}
      aria-hidden={!present || undefined}
      inert={!present}
      initial={animate ? { opacity: 0, y: toast ? 4 : 0 } : false}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0 }}
      transition={{
        duration: animate ? controlMotion.feedback : 0,
        ease: controlMotion.ease,
      }}
    >
      {toast && Icon && <Icon className={s.icon} aria-hidden />}
      <span>{item.text}</span>
      {item.onDismiss && (
        <button
          className={s.close}
          aria-label={`Dismiss ${item.text}`}
          type="button"
          disabled={!present}
          onClick={(e) => dismiss(e.currentTarget)}
        >
          <X size="1em" strokeWidth={1.4} aria-hidden />
        </button>
      )}
    </motion.div>
  );
}
/** Controlled notices. Toast notices route through Sonner; inline notices render in flow. */
export function FeedbackMessages({
  label,
  items,
  presentation = "toast",
  returnFocusRef,
}: FeedbackMessagesProps) {
  const host = useRef<HTMLDivElement>(null),
    region = useRef<HTMLDivElement>(null);
  const anchor = "--feedback-" + useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const isToast = presentation === "toast";
  const [announcement, setAnnouncement] = useState("");
  const announced = useRef(new Map<string, string>());
  const activeToastIds = useRef(new Map<string, string>());

  useEffect(() => {
    if (!isToast) return;
    const nextIds = new Set(items.map((item) => item.id));
    for (const [id] of activeToastIds.current) {
      if (!nextIds.has(id)) {
        sonnerToast.dismiss(id);
        activeToastIds.current.delete(id);
      }
    }
    for (const item of items) {
      const prevText = activeToastIds.current.get(item.id);
      if (prevText === item.text) continue;
      activeToastIds.current.set(item.id, item.text);
      const opts = {
        id: item.id,
        onDismiss: () => {
          activeToastIds.current.delete(item.id);
          item.onDismiss?.();
        },
        onAutoClose: () => {
          activeToastIds.current.delete(item.id);
          item.onDismiss?.();
        },
      };
      if (item.tone === "success") sonnerToast.success(item.text, opts);
      else if (item.tone === "warning") sonnerToast.warning(item.text, opts);
      else sonnerToast(item.text, opts);
    }
  }, [items, isToast]);

  useEffect(() => {
    if (!isToast) return;
    return () => {
      for (const id of activeToastIds.current.keys()) {
        sonnerToast.dismiss(id);
      }
      activeToastIds.current.clear();
    };
  }, [isToast]);

  useLayoutEffect(() => {
    const el = region.current;
    if (
      isToast ||
      !el ||
      !("showPopover" in el) ||
      !CSS.supports("anchor-name", "--test") ||
      !CSS.supports("width", "anchor-size(width)")
    )
      return;
    el.popover = "manual";
    el.showPopover();
    return () => {
      el.hidePopover();
      el.removeAttribute("popover");
    };
  }, [isToast]);

  useEffect(() => {
    if (isToast) return;
    const fresh = items.filter(
      (item) => announced.current.get(item.id) !== item.text,
    );
    announced.current = new Map(items.map((item) => [item.id, item.text]));
    const text = fresh.map((item) => item.text).join(". ");
    if (!text) {
      if (items.length === 0) setAnnouncement("");
      return;
    }
    const doc = document as Document & { ariaNotify?: (text: string) => void };
    if (doc.ariaNotify) doc.ariaNotify(text);
    else setAnnouncement(text);
  }, [items, isToast]);

  if (isToast) return null;

  function dismiss(item: FeedbackItem, button: HTMLButtonElement) {
    if (button === document.activeElement) {
      const buttons = Array.from(
        region.current?.querySelectorAll<HTMLButtonElement>("button:enabled") ??
          [],
      );
      const index = buttons.indexOf(button);
      (
        buttons[index + 1] ??
        buttons[index - 1] ??
        returnFocusRef?.current ??
        host.current
      )?.focus();
    }
    item.onDismiss?.();
  }
  return (
    <div
      className={[s.host, s.theme].join(" ")}
      ref={host}
      tabIndex={-1}
      style={{ anchorName: anchor } as CSSProperties}
    >
      <div
        role="region"
        aria-label={label}
        ref={region}
        className={s.group}
        style={{ positionAnchor: anchor } as CSSProperties}
      >
        <AnimatePresence>
          {items.map((item) => (
            <Message
              key={item.id}
              item={item}
              presentation={presentation}
              dismiss={(button) => dismiss(item, button)}
            />
          ))}
        </AnimatePresence>
      </div>
      <span role="status" aria-atomic="true" className={s.srOnly}>
        {announcement}
      </span>
    </div>
  );
}
