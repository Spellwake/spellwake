import { useEffect, useRef } from "react";
import { toast } from "@spellwake/ui";
import { formatCoinText } from "./coin-text";

export type ToastFeedbackItem = {
  id: string;
  text: string;
  tone?: "default" | "success" | "error" | undefined;
  onDismiss?: (() => void) | undefined;
};

/**
 * Bridges reactive notice/error lists to Sonner toasts without rendering legacy
 * inline `<FeedbackMessages>` containers. Deduplicates by `id + text` so re-renders
 * never re-fire the same toast, and calls `onDismiss` when the toast closes.
 */
export function useToastFeedback(
  items: readonly ToastFeedbackItem[],
  defaultTone: "default" | "error" = "default",
): void {
  const shown = useRef<Map<string, string>>(new Map());

  useEffect(() => {
    const activeIds = new Set<string>();
    for (const item of items) {
      activeIds.add(item.id);
      if (shown.current.get(item.id) === item.text) continue;
      shown.current.set(item.id, item.text);
      const options = {
        id: item.id,
        ...(item.onDismiss
          ? { onDismiss: item.onDismiss, onAutoClose: item.onDismiss }
          : {}),
      };
      const resolvedTone = item.tone ?? defaultTone;
      const content = formatCoinText(item.text);
      if (resolvedTone === "error") toast.error(content, options);
      else if (resolvedTone === "success") toast.success(content, options);
      else toast(content, options);
    }
    for (const id of shown.current.keys()) {
      if (!activeIds.has(id)) {
        shown.current.delete(id);
      }
    }
  }, [items, defaultTone]);
}
