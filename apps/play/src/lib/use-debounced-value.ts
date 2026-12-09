import { useEffect, useState } from "react";

/**
 * Delays updates to a value by `delayMs` so rapid typing does not fire a
 * network request on every keystroke. Empty strings flush immediately so
 * clearing a search box feels instant.
 */
export function useDebouncedValue<T>(value: T, delayMs = 220): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    if (value === "" || value === null) {
      setDebounced(value);
      return;
    }
    const timer = window.setTimeout(() => setDebounced(value), delayMs);
    return () => window.clearTimeout(timer);
  }, [value, delayMs]);
  return debounced;
}
