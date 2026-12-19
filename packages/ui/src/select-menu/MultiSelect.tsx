import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { Check, ChevronDown, X } from "../icons";
import * as s from "./multiSelect.css";

export interface MultiSelectProps {
  label: string;
  options: readonly string[];
  optionIcon?: (option: string) => ReactElement | null;
  values: readonly string[];
  placeholder?: string;
  onValuesChange: (next: string[]) => void;
}

/**
 * Mantine-inspired searchable MultiSelect combobox for @spellwake/ui:
 * - Selected values render as removable pills inside the input frame.
 * - Pressing Backspace with an empty search input removes the last pill.
 * - Floating frosted dropdown never pushes surrounding layout or triggers
 *   parent scrollbar jumps.
 */
export function MultiSelect({
  label,
  options,
  optionIcon,
  values,
  placeholder = "Any",
  onValuesChange,
}: MultiSelectProps): ReactElement {
  const id = useId();
  const rootRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (target && !rootRef.current?.contains(target)) {
        setOpen(false);
        setQuery("");
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        setOpen(false);
        setQuery("");
      }
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    document.addEventListener("keydown", onKeyDown, true);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown, true);
      document.removeEventListener("keydown", onKeyDown, true);
    };
  }, [open]);

  const needle = query.trim().toLowerCase();
  const filtered = useMemo(
    () =>
      options.filter((opt) => opt.toLowerCase().includes(needle)),
    [options, needle],
  );

  const toggle = (option: string) => {
    if (values.includes(option)) {
      onValuesChange(values.filter((v) => v !== option));
    } else {
      onValuesChange([...values, option]);
    }
    setQuery("");
    inputRef.current?.focus();
  };

  return (
    <div ref={rootRef} className={s.root}>
      <div
        className={s.control}
        data-open={open ? "true" : undefined}
        onClick={() => {
          setOpen(true);
          inputRef.current?.focus();
        }}
      >
        {values.map((val) => (
          <span key={val} className={s.pill}>
            <span>{val}</span>
            <button
              type="button"
              className={s.pillRemove}
              aria-label={`Remove ${val}`}
              onClick={(event) => {
                event.stopPropagation();
                onValuesChange(values.filter((v) => v !== val));
              }}
            >
              <X size={11} strokeWidth={2.2} aria-hidden="true" />
            </button>
          </span>
        ))}
        <input
          ref={inputRef}
          className={s.input}
          role="combobox"
          aria-label={label}
          aria-expanded={open}
          aria-controls={`${id}-listbox`}
          placeholder={values.length === 0 ? placeholder : ""}
          value={query}
          onFocus={() => setOpen(true)}
          onChange={(event) => {
            setQuery(event.currentTarget.value);
            if (!open) setOpen(true);
          }}
          onKeyDown={(event) => {
            if (event.key === "Backspace" && query === "" && values.length > 0) {
              event.preventDefault();
              onValuesChange(values.slice(0, -1));
            } else if (event.key === "Enter" && filtered.length > 0) {
              event.preventDefault();
              const first = filtered[0];
              if (first) toggle(first);
            }
          }}
        />
        <span className={s.chevron} aria-hidden="true">
          <ChevronDown size={17} strokeWidth={1.8} />
        </span>
      </div>

      {open && (
        <div
          id={`${id}-listbox`}
          className={s.dropdown}
          role="listbox"
          aria-label={label}
          aria-multiselectable="true"
        >
          {filtered.length > 0 ? (
            filtered.map((opt) => {
              const selected = values.includes(opt);
              return (
                <button
                  key={opt}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  className={s.option}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => toggle(opt)}
                >
                  <span className={s.optionLabel}>{optionIcon?.(opt)}{opt}</span>
                  {selected && (
                    <Check className={s.checkIcon} aria-hidden="true" />
                  )}
                </button>
              );
            })
          ) : (
            <p className={s.empty}>No matching options</p>
          )}
        </div>
      )}
    </div>
  );
}
