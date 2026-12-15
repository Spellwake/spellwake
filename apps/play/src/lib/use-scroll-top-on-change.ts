import { useEffect, useRef, type RefObject } from "react";

/**
 * Jumps a scrollable container back to the top whenever a search query or
 * filter key changes, skipping the initial mount.
 */
export function useScrollTopOnChange(
  ref: RefObject<HTMLElement | null>,
  key: unknown,
): void {
  const isFirst = useRef(true);
  useEffect(() => {
    if (isFirst.current) {
      isFirst.current = false;
      return;
    }
    const element = ref.current;
    if (element && element.scrollTop !== 0) {
      element.scrollTop = 0;
    }
  }, [ref, key]);
}
