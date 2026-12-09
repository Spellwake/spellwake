import {
  Fragment,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import * as Select from "@radix-ui/react-select";
import {
  autoUpdate,
  flip,
  offset,
  shift,
  size as floatingSize,
  useFloating,
} from "@floating-ui/react-dom";
import { Check, ChevronDown, Search } from "../icons";
import * as s from "../controls.css";
import { designPixels } from "../design-pixels";

export interface SelectOption {
  value: string;
  label: string;
  /** Optional leading icon rendered in the option row and in the trigger when selected. */
  leading?: ReactNode;
  /** Optional trailing content (e.g. coin price) rendered on the right of the option row and trigger. */
  trailing?: ReactNode;
  /** Optional secondary content (e.g. wrapping treatment tags) rendered beneath the label in the option row. */
  secondary?: ReactNode;
  /** Optional extra search terms matched when `searchable` is enabled. */
  keywords?: string;
  /** Optional hairline divider rendered immediately above this option in the menu. */
  dividerBefore?: boolean;
  disabled?: boolean;
}
export interface SelectMenuProps {
  label: string;
  leadingIcon?: ReactNode;
  valuePrefix?: string;
  variant?: "form" | "toolbar";
  size?: "default" | "compact";
  value: string;
  options: readonly SelectOption[];
  onValueChange: (value: string) => void;
  disabled?: boolean;
  defaultOpen?: boolean;
  name?: string;
  /** Placeholder shown in the trigger when no option matches `value`. */
  placeholder?: string;
  /** Render a filterable search input at the top of the dropdown menu. */
  searchable?: boolean;
  /** Placeholder shown in the search box when `searchable` is true. */
  searchPlaceholder?: string;
  /** Message shown when `options` is empty (defaults to "None found"). */
  emptyMessage?: string;
}

function SearchableSelectMenu({
  label,
  options,
  leadingIcon,
  valuePrefix,
  placeholder,
  variant = "form",
  size = "default",
  value,
  onValueChange,
  disabled = false,
  defaultOpen = false,
  searchPlaceholder = "Search…",
  emptyMessage = "None found",
}: SelectMenuProps) {
  const listboxId = useId();
  const [open, setOpen] = useState(defaultOpen);
  const [query, setQuery] = useState("");
  const [highlightedIndex, setHighlightedIndex] = useState(0);
  const [portalContainer, setPortalContainer] = useState<HTMLElement | null>(
    null,
  );
  const triggerElRef = useRef<HTMLButtonElement | null>(null);
  const popupElRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  const selectedOption = options.find((option) => option.value === value);
  const triggerLeading = selectedOption?.leading ?? leadingIcon;
  const usesOptionLeading = selectedOption?.leading !== undefined;
  const isCompact = size === "compact";

  const filtered = useMemo(() => {
    const rawQuery = query.trim();
    if (!rawQuery) return options;

    // Normalize punctuation/hyphens to spaces so "pre-release" matches "Prerelease"
    // and multi-word queries like "star prerelease" match "Star Trek Prerelease Pack".
    const normalize = (s: string) =>
      s
        .toLowerCase()
        .normalize("NFKD")
        .replace(/[\u0300-\u036f]/g, "")
        .replace(/['’]/g, "")
        .replace(/[^a-z0-9]+/g, " ")
        .trim();

    const compact = (s: string) => normalize(s).replace(/\s+/g, "");

    const qNorm = normalize(rawQuery);
    const qCompact = compact(rawQuery);
    const tokens = qNorm.split(/\s+/).filter(Boolean);
    if (tokens.length === 0) return options;

    const scored: Array<{ opt: SelectOption; score: number }> = [];
    for (const opt of options) {
      const labelNorm = normalize(opt.label);
      const hayNorm = `${labelNorm} ${normalize(opt.keywords ?? "")} ${normalize(opt.value)}`;
      const hayCompact = `${compact(opt.label)} ${compact(opt.keywords ?? "")}`;

      // Every token must match either as a word/substring in normalized text
      // or inside the space-collapsed compact string (handles "pre-release" <-> "prerelease").
      const allMatch =
        tokens.every(
          (tok) => hayNorm.includes(tok) || hayCompact.includes(tok),
        ) || (qCompact.length >= 3 && hayCompact.includes(qCompact));
      if (!allMatch) continue;

      let score = 0;
      if (labelNorm === qNorm || compact(opt.label) === qCompact) score = 3;
      else if (
        labelNorm.startsWith(qNorm) ||
        compact(opt.label).startsWith(qCompact)
      )
        score = 2;
      else if (labelNorm.includes(qNorm) || compact(opt.label).includes(qCompact))
        score = 1;
      scored.push({ opt, score });
    }

    return scored
      .sort((a, b) => b.score - a.score)
      .map((entry) => entry.opt);
  }, [options, query]);

  const viewportBoundary =
    typeof document !== "undefined" ? document.documentElement : undefined;

  const { refs, floatingStyles } = useFloating({
    open,
    placement: "bottom-start",
    strategy: "fixed",
    whileElementsMounted: autoUpdate,
    middleware: [
      offset(5),
      flip({ padding: 10, boundary: viewportBoundary }),
      shift({ padding: 10, boundary: viewportBoundary }),
      floatingSize({
        padding: 10,
        boundary: viewportBoundary,
        apply({ rects, availableWidth, availableHeight, elements }) {
          const fixedWidth = Math.min(
            Math.max(rects.reference.width, 320),
            Math.max(240, availableWidth),
          );
          elements.floating.style.width = `${fixedWidth}px`;
          elements.floating.style.minWidth = `${fixedWidth}px`;
          elements.floating.style.maxWidth = `min(${fixedWidth}px, calc(100vw - 20px))`;
          elements.floating.style.maxHeight = `${Math.max(180, Math.min(340, availableHeight))}px`;
        },
      }),
    ],
  });

  const setTriggerNode = useCallback(
    (node: HTMLButtonElement | null) => {
      triggerElRef.current = node;
      refs.setReference(node);
      setPortalContainer(node?.closest("dialog") ?? null);
    },
    [refs],
  );

  const setPopupNode = useCallback(
    (node: HTMLDivElement | null) => {
      popupElRef.current = node;
      refs.setFloating(node);
      if (node && typeof node.showPopover === "function") {
        try {
          if (!node.matches(":popover-open")) node.showPopover();
        } catch {
          // Ignore if popover cannot be promoted (e.g., disconnected node).
        }
      }
    },
    [refs],
  );

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    const activeIdx = filtered.findIndex(
      (opt) => opt.value === value && !opt.disabled,
    );
    setHighlightedIndex(activeIdx >= 0 ? activeIdx : 0);
    const raf = window.requestAnimationFrame(() => {
      searchInputRef.current?.focus({ preventScroll: true });
    });
    return () => window.cancelAnimationFrame(raf);
  }, [open]);

  useEffect(() => {
    setHighlightedIndex(0);
  }, [query]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      const target = event.target as Node | null;
      if (
        !target ||
        triggerElRef.current?.contains(target) ||
        popupElRef.current?.contains(target)
      ) {
        return;
      }
      setOpen(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setOpen(false);
        triggerElRef.current?.focus();
      }
    };
    document.addEventListener("mousedown", onPointerDown, true);
    document.addEventListener("keydown", onKeyDown, true);
    return () => {
      document.removeEventListener("mousedown", onPointerDown, true);
      document.removeEventListener("keydown", onKeyDown, true);
    };
  }, [open]);

  const choose = (opt: SelectOption) => {
    if (opt.disabled) return;
    setOpen(false);
    onValueChange(opt.value);
    triggerElRef.current?.focus();
  };

  const moveHighlight = (delta: 1 | -1) => {
    if (filtered.length === 0) return;
    let next = highlightedIndex;
    for (let step = 0; step < filtered.length; step += 1) {
      next = (next + delta + filtered.length) % filtered.length;
      if (!filtered[next]?.disabled) {
        setHighlightedIndex(next);
        return;
      }
    }
  };

  const targetContainer =
    portalContainer ?? (typeof document !== "undefined" ? document.body : null);

  return (
    <>
      <button
        ref={setTriggerNode}
        type="button"
        role="combobox"
        aria-label={label}
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-controls={open ? listboxId : undefined}
        disabled={disabled}
        className={s.trigger}
        data-variant={variant === "toolbar" ? "toolbar" : undefined}
        data-size={isCompact ? "compact" : undefined}
        data-state={open ? "open" : "closed"}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span
          className={s.triggerLabel}
          style={
            triggerLeading || valuePrefix
              ? { display: "inline-flex", alignItems: "center", gap: "0.5em" }
              : undefined
          }
        >
          {triggerLeading && (
            <span
              aria-hidden="true"
              className={s.icon}
              data-size={isCompact ? "compact" : undefined}
              style={{
                opacity: usesOptionLeading ? 1 : 0.72,
                flexShrink: 0,
                lineHeight: 0,
              }}
            >
              {triggerLeading}
            </span>
          )}
          {valuePrefix}
          <span
            style={{
              minWidth: 0,
              overflow: "hidden",
              textOverflow: "ellipsis",
              whiteSpace: "nowrap",
            }}
          >
            {selectedOption?.label ?? placeholder ?? value}
          </span>
        </span>
        {selectedOption?.trailing && (
          <span
            style={{
              flexShrink: 0,
              display: "inline-flex",
              alignItems: "center",
              marginLeft: "auto",
              paddingLeft: "8px",
            }}
          >
            {selectedOption.trailing}
          </span>
        )}
        <span className={s.caret} aria-hidden="true">
          <ChevronDown
            size={isCompact ? designPixels(16) : designPixels(20)}
            aria-hidden="true"
          />
        </span>
      </button>

      {open &&
        targetContainer &&
        createPortal(
          <div
            ref={setPopupNode}
            popover="manual"
            className={s.popup}
            style={{ ...floatingStyles, margin: 0, width: "auto" }}
          >
            <div className={s.selectSearchRow}>
              <Search
                style={{ width: "14px", height: "14px", flexShrink: 0 }}
                aria-hidden="true"
              />
              <input
                ref={searchInputRef}
                type="text"
                className={s.selectSearchInput}
                aria-label={`Search ${label}`}
                placeholder={searchPlaceholder}
                value={query}
                onChange={(event) => setQuery(event.currentTarget.value)}
                onKeyDown={(event) => {
                  if (event.key === "ArrowDown") {
                    event.preventDefault();
                    moveHighlight(1);
                  } else if (event.key === "ArrowUp") {
                    event.preventDefault();
                    moveHighlight(-1);
                  } else if (event.key === "Enter") {
                    event.preventDefault();
                    const picked = filtered[highlightedIndex];
                    if (picked) choose(picked);
                  }
                }}
              />
            </div>
            <div
              id={listboxId}
              role="listbox"
              aria-label={label}
              className={s.viewport}
            >
              {filtered.length === 0 ? (
                <div className={s.selectEmpty}>
                  {options.length === 0 ? emptyMessage : "No matches"}
                </div>
              ) : (
                filtered.map((option, idx) => {
                  const isSelected = option.value === value;
                  const isHighlighted = idx === highlightedIndex;
                  return (
                    <Fragment key={option.value}>
                      {option.dividerBefore && !query.trim() && (
                        <div
                          className={s.dividerLineHorizontal}
                          style={{ marginBlock: "5px" }}
                        />
                      )}
                      <div
                        role="option"
                        aria-selected={isSelected}
                        aria-disabled={option.disabled || undefined}
                        className={s.option}
                        data-size={isCompact ? "compact" : undefined}
                        data-state={isSelected ? "checked" : "unchecked"}
                        data-highlighted={isHighlighted ? "" : undefined}
                        data-disabled={option.disabled ? "" : undefined}
                        onMouseEnter={() => setHighlightedIndex(idx)}
                        onMouseDown={(event) => {
                          event.preventDefault();
                          choose(option);
                        }}
                      >
                        {option.leading ? (
                          <span
                            style={{
                              display: "flex",
                              flex: "1 1 auto",
                              alignItems: option.secondary
                                ? "flex-start"
                                : "center",
                              gap: "0.55em",
                              minWidth: 0,
                              overflow: "hidden",
                            }}
                          >
                            <span
                              aria-hidden="true"
                              className={s.icon}
                              data-size={isCompact ? "compact" : undefined}
                              style={{
                                flexShrink: 0,
                                lineHeight: 0,
                                marginTop: option.secondary ? "2px" : undefined,
                              }}
                            >
                              {option.leading}
                            </span>
                            <span
                              style={{
                                display: "flex",
                                flexDirection: "column",
                                gap: "3px",
                                minWidth: 0,
                                flex: "1 1 auto",
                                overflow: "hidden",
                              }}
                            >
                              <span
                                style={{
                                  minWidth: 0,
                                  overflow: "hidden",
                                  textOverflow: "ellipsis",
                                  whiteSpace: "nowrap",
                                }}
                              >
                                {option.label}
                              </span>
                              {option.secondary}
                            </span>
                          </span>
                        ) : (
                          <span
                            style={{
                              display: "flex",
                              flexDirection: "column",
                              gap: "3px",
                              minWidth: 0,
                              flex: "1 1 auto",
                              overflow: "hidden",
                            }}
                          >
                            <span
                              style={{
                                minWidth: 0,
                                overflow: "hidden",
                                textOverflow: "ellipsis",
                                whiteSpace: "nowrap",
                              }}
                            >
                              {option.label}
                            </span>
                            {option.secondary}
                          </span>
                        )}
                        {option.trailing && (
                          <span
                            style={{
                              flexShrink: 0,
                              display: "inline-flex",
                              alignItems: "center",
                              marginLeft: "10px",
                            }}
                          >
                            {option.trailing}
                          </span>
                        )}
                        <span
                          aria-hidden="true"
                          style={{
                            width: designPixels(15),
                            flexShrink: 0,
                            display: "inline-flex",
                            alignItems: "center",
                            justifyContent: "center",
                          }}
                        >
                          {isSelected && (
                            <Check size={designPixels(15)} aria-hidden="true" />
                          )}
                        </span>
                      </div>
                    </Fragment>
                  );
                })
              )}
            </div>
          </div>,
          targetContainer,
        )}
    </>
  );
}

export function SelectMenu({
  label,
  options,
  leadingIcon,
  valuePrefix,
  placeholder,
  variant = "form",
  size = "default",
  searchable = false,
  searchPlaceholder,
  ...props
}: SelectMenuProps) {
  if (searchable) {
    return (
      <SearchableSelectMenu
        label={label}
        options={options}
        variant={variant}
        size={size}
        searchable
        {...(leadingIcon !== undefined ? { leadingIcon } : {})}
        {...(valuePrefix !== undefined ? { valuePrefix } : {})}
        {...(placeholder !== undefined ? { placeholder } : {})}
        {...(searchPlaceholder !== undefined ? { searchPlaceholder } : {})}
        {...props}
      />
    );
  }
  const selectedOption = options.find((option) => option.value === props.value);
  const triggerLeading = selectedOption?.leading ?? leadingIcon;
  const usesOptionLeading = selectedOption?.leading !== undefined;
  const isCompact = size === "compact";
  const [portalContainer, setPortalContainer] = useState<HTMLElement | null>(
    null,
  );
  const setTriggerNode = useCallback((node: HTMLButtonElement | null) => {
    setPortalContainer(node?.closest("dialog") ?? null);
  }, []);

  return (
    <Select.Root {...props}>
      <Select.Trigger
        ref={setTriggerNode}
        aria-label={label}
        className={s.trigger}
        data-variant={variant === "toolbar" ? "toolbar" : undefined}
        data-size={isCompact ? "compact" : undefined}
      >
        {triggerLeading || valuePrefix ? (
          <span
            className={s.triggerLabel}
            style={{ display: "inline-flex", alignItems: "center", gap: "0.5em" }}
          >
            {triggerLeading && (
              <span
                aria-hidden="true"
                className={s.icon}
                data-size={isCompact ? "compact" : undefined}
                style={{
                  opacity: usesOptionLeading ? 1 : 0.72,
                  flexShrink: 0,
                  lineHeight: 0,
                }}
              >
                {triggerLeading}
              </span>
            )}
            {valuePrefix}
            <span
              style={{
                minWidth: 0,
                overflow: "hidden",
                textOverflow: "ellipsis",
                whiteSpace: "nowrap",
              }}
            >
              <Select.Value placeholder={placeholder} />
            </span>
          </span>
        ) : (
          <Select.Value placeholder={placeholder} />
        )}
        <Select.Icon className={s.caret}>
          <ChevronDown
            size={isCompact ? designPixels(16) : designPixels(20)}
            aria-hidden="true"
          />
        </Select.Icon>
      </Select.Trigger>
      <Select.Portal container={portalContainer ?? undefined}>
        <Select.Content
          position="popper"
          align="start"
          sideOffset={5}
          collisionPadding={10}
          collisionBoundary={portalContainer ?? undefined}
          className={s.popup}
        >
          <Select.Viewport className={s.viewport}>
            {options.map((option) => (
              <Fragment key={option.value}>
                {option.dividerBefore && (
                  <Select.Separator
                    className={s.dividerLineHorizontal}
                    style={{ marginBlock: "5px" }}
                  />
                )}
                <Select.Item
                  value={option.value}
                  disabled={option.disabled ?? false}
                  className={s.option}
                  data-size={isCompact ? "compact" : undefined}
                >
                  {option.leading ? (
                    <span
                      style={{
                        display: "flex",
                        flex: "1 1 auto",
                        alignItems: "center",
                        gap: "0.55em",
                        minWidth: 0,
                        overflow: "hidden",
                        whiteSpace: "nowrap",
                      }}
                    >
                      <span
                        aria-hidden="true"
                        className={s.icon}
                        data-size={isCompact ? "compact" : undefined}
                        style={{
                          flexShrink: 0,
                          lineHeight: 0,
                        }}
                      >
                        {option.leading}
                      </span>
                      <span
                        style={{
                          minWidth: 0,
                          flex: "1 1 auto",
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                          whiteSpace: "nowrap",
                        }}
                      >
                        <Select.ItemText>{option.label}</Select.ItemText>
                      </span>
                    </span>
                  ) : (
                    <Select.ItemText>{option.label}</Select.ItemText>
                  )}
                  <Select.ItemIndicator className={s.caret}>
                    <Check
                      size={isCompact ? designPixels(15) : designPixels(20)}
                      aria-hidden="true"
                    />
                  </Select.ItemIndicator>
                </Select.Item>
              </Fragment>
            ))}
          </Select.Viewport>
        </Select.Content>
      </Select.Portal>
    </Select.Root>
  );
}
