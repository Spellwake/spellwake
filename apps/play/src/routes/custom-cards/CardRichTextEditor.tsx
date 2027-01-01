import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import {
  Node,
  mergeAttributes,
  InputRule,
  PasteRule,
} from "@tiptap/core";
import { EditorContent, useEditor } from "@tiptap/react";
import StarterKit from "@tiptap/starter-kit";
import Placeholder from "@tiptap/extension-placeholder";
import { Bold, Italic, Redo2, Undo2 } from "lucide-react";
import {
  manaSymbolUrl,
  normalizeManaSymbolToken,
} from "@spellwake/card-renderer";
import { List, Plus, Search } from "@spellwake/ui/icons";
import {
  manaCostToTipTapDoc,
  markupToTipTapDoc,
  normalizeShorthandManaCost,
  stripCardRichMarkup,
  tiptapDocToMarkup,
} from "../../custom-cards/rich-text-markup";
import * as s from "./custom-cards.css";

export {
  markupToTipTapDoc,
  normalizeShorthandManaCost,
  stripCardRichMarkup,
  tiptapDocToMarkup,
};

type SymbolPickerEntry = {
  token: string;
  label: string;
  dividerBefore?: boolean;
  /** True for dark-ink uncircled Scryfall symbols (e.g. {TK}, {PW}, {CHAOS}) so they stay legible on dark menus. */
  invertOnDark?: boolean;
};

/** Non-mana action & special symbols placed at the top of the rules-text symbol picker. */
const NON_MANA_PICKER_SYMBOLS: readonly SymbolPickerEntry[] = [
  { token: "{T}", label: "Tap {T}" },
  { token: "{Q}", label: "Untap {Q}" },
  { token: "{E}", label: "Energy {E}" },
  { token: "{TK}", label: "Ticket {TK}", invertOnDark: true },
  { token: "{A}", label: "Acorn {A}" },
  { token: "{PW}", label: "Planeswalker {PW}", invertOnDark: true },
  { token: "{CHAOS}", label: "Chaos {CHAOS}", invertOnDark: true },
];

/** Full canonical mana pip set shared by Mana Cost and Rules Text pickers. */
const MANA_COST_PICKER_SYMBOLS: readonly SymbolPickerEntry[] = [
  { token: "{W}", label: "White {W}" },
  { token: "{U}", label: "Blue {U}" },
  { token: "{B}", label: "Black {B}" },
  { token: "{R}", label: "Red {R}" },
  { token: "{G}", label: "Green {G}" },
  { token: "{C}", label: "Colorless {C}" },
  { token: "{S}", label: "Snow {S}" },
  { token: "{X}", label: "Variable {X}", dividerBefore: true },
  { token: "{Y}", label: "Variable {Y}" },
  { token: "{Z}", label: "Variable {Z}" },
  { token: "{0}", label: "Generic {0}" },
  { token: "{1}", label: "Generic {1}" },
  { token: "{2}", label: "Generic {2}" },
  { token: "{3}", label: "Generic {3}" },
  { token: "{4}", label: "Generic {4}" },
  { token: "{5}", label: "Generic {5}" },
  { token: "{6}", label: "Generic {6}" },
  { token: "{7}", label: "Generic {7}" },
  { token: "{8}", label: "Generic {8}" },
  { token: "{9}", label: "Generic {9}" },
  { token: "{10}", label: "Generic {10}" },
  { token: "{11}", label: "Generic {11}" },
  { token: "{12}", label: "Generic {12}" },
  { token: "{13}", label: "Generic {13}" },
  { token: "{14}", label: "Generic {14}" },
  { token: "{15}", label: "Generic {15}" },
  { token: "{16}", label: "Generic {16}" },
  { token: "{17}", label: "Generic {17}" },
  { token: "{18}", label: "Generic {18}" },
  { token: "{19}", label: "Generic {19}" },
  { token: "{20}", label: "Generic {20}" },
  { token: "{W/P}", label: "Phyrexian White {W/P}", dividerBefore: true },
  { token: "{U/P}", label: "Phyrexian Blue {U/P}" },
  { token: "{B/P}", label: "Phyrexian Black {B/P}" },
  { token: "{R/P}", label: "Phyrexian Red {R/P}" },
  { token: "{G/P}", label: "Phyrexian Green {G/P}" },
  { token: "{C/P}", label: "Phyrexian Colorless {C/P}" },
  { token: "{P}", label: "Phyrexian {P}" },
  { token: "{W/U}", label: "Hybrid {W/U}", dividerBefore: true },
  { token: "{U/B}", label: "Hybrid {U/B}" },
  { token: "{B/R}", label: "Hybrid {B/R}" },
  { token: "{R/G}", label: "Hybrid {R/G}" },
  { token: "{G/W}", label: "Hybrid {G/W}" },
  { token: "{W/B}", label: "Hybrid {W/B}" },
  { token: "{U/R}", label: "Hybrid {U/R}" },
  { token: "{B/G}", label: "Hybrid {B/G}" },
  { token: "{R/W}", label: "Hybrid {R/W}" },
  { token: "{G/U}", label: "Hybrid {G/U}" },
  { token: "{2/W}", label: "Twobrid {2/W}", dividerBefore: true },
  { token: "{2/U}", label: "Twobrid {2/U}" },
  { token: "{2/B}", label: "Twobrid {2/B}" },
  { token: "{2/R}", label: "Twobrid {2/R}" },
  { token: "{2/G}", label: "Twobrid {2/G}" },
  { token: "{C/W}", label: "Colorless Hybrid {C/W}", dividerBefore: true },
  { token: "{C/U}", label: "Colorless Hybrid {C/U}" },
  { token: "{C/B}", label: "Colorless Hybrid {C/B}" },
  { token: "{C/R}", label: "Colorless Hybrid {C/R}" },
  { token: "{C/G}", label: "Colorless Hybrid {C/G}" },
  { token: "{W/U/P}", label: "Phyrexian Hybrid {W/U/P}", dividerBefore: true },
  { token: "{U/B/P}", label: "Phyrexian Hybrid {U/B/P}" },
  { token: "{B/R/P}", label: "Phyrexian Hybrid {B/R/P}" },
  { token: "{R/G/P}", label: "Phyrexian Hybrid {R/G/P}" },
  { token: "{G/W/P}", label: "Phyrexian Hybrid {G/W/P}" },
  { token: "{W/B/P}", label: "Phyrexian Hybrid {W/B/P}" },
  { token: "{U/R/P}", label: "Phyrexian Hybrid {U/R/P}" },
  { token: "{B/G/P}", label: "Phyrexian Hybrid {B/G/P}" },
  { token: "{R/W/P}", label: "Phyrexian Hybrid {R/W/P}" },
  { token: "{G/U/P}", label: "Phyrexian Hybrid {G/U/P}" },
];

const RULES_TEXT_PICKER_SYMBOLS: readonly SymbolPickerEntry[] = [
  ...NON_MANA_PICKER_SYMBOLS,
  ...MANA_COST_PICKER_SYMBOLS.map((item, idx) =>
    idx === 0 ? { ...item, dividerBefore: true } : item,
  ),
];

const INVERT_ON_DARK_TOKENS = new Set(["{TK}", "{PW}", "{CHAOS}"]);

/** Pressing a tool must not take the caret out of the text it formats. */
const keepCaret = (event: PreventableEvent): void => event.preventDefault();
type PreventableEvent = { preventDefault: () => void };

function resolveManaSymbolUrl(token: string): string | null {
  return manaSymbolUrl(token);
}

function SymbolPickerPopover({
  ariaLabel,
  items,
  align = "start",
  onSelect,
  renderTrigger,
}: {
  ariaLabel: string;
  items: readonly SymbolPickerEntry[];
  align?: "start" | "end";
  onSelect: (token: string) => void;
  renderTrigger: (props: {
    open: boolean;
    onClick: () => void;
    buttonRef: React.RefObject<HTMLButtonElement | null>;
  }) => ReactElement;
}): ReactElement {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [highlightedIndex, setHighlightedIndex] = useState(0);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return items;
    const bareQ = q.replace(/[{}]/g, "");
    return items.filter((item) => {
      const lbl = item.label.toLowerCase();
      const tok = item.token.toLowerCase();
      const bareTok = tok.replace(/[{}]/g, "");
      return lbl.includes(q) || tok.includes(q) || bareTok.includes(bareQ);
    });
  }, [items, query]);

  useEffect(() => {
    setHighlightedIndex(0);
  }, [query, open]);

  useEffect(() => {
    if (!open) {
      setQuery("");
      setPos(null);
      return;
    }
    const updatePos = () => {
      const rect = triggerRef.current?.getBoundingClientRect();
      if (!rect) return;
      // The popover is sized in design pixels, so measure it at the live density.
      const density =
        parseFloat(getComputedStyle(document.documentElement).fontSize) / 16 || 1;
      const menuW = 248 * density;
      const menuMaxH = 340 * density;
      const rawLeft = align === "end" ? rect.right - menuW : rect.left;
      const left = Math.max(8, Math.min(rawLeft, window.innerWidth - menuW - 8));
      const spaceBelow = window.innerHeight - rect.bottom - 8;
      const top =
        spaceBelow >= 200 || spaceBelow >= rect.top
          ? rect.bottom + 6
          : Math.max(8, rect.top - Math.min(menuMaxH, rect.top - 8) - 6);
      setPos({ top, left });
    };
    updatePos();
    const onPointerDown = (event: MouseEvent) => {
      const target = event.target as HTMLElement | null;
      if (
        !target ||
        popoverRef.current?.contains(target) ||
        triggerRef.current?.contains(target)
      ) {
        return;
      }
      setOpen(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        setOpen(false);
        triggerRef.current?.focus();
      }
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", updatePos);
    window.addEventListener("scroll", updatePos, true);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", updatePos);
      window.removeEventListener("scroll", updatePos, true);
    };
  }, [open, align]);

  useEffect(() => {
    if (!open || !pos) return;
    const raf = window.requestAnimationFrame(() => {
      searchRef.current?.focus({ preventScroll: true });
    });
    return () => window.cancelAnimationFrame(raf);
  }, [open, pos]);

  const choose = (token: string) => {
    setOpen(false);
    onSelect(token);
  };

  return (
    <span className={s.symbolPickerAnchor}>
      {renderTrigger({
        open,
        onClick: () => setOpen((prev) => !prev),
        buttonRef: triggerRef,
      })}
      {open &&
        pos &&
        typeof document !== "undefined" &&
        createPortal(
          <div
            ref={popoverRef}
            className={s.symbolPopover}
            style={{ top: `${pos.top}px`, left: `${pos.left}px` }}
            role="dialog"
            aria-label={ariaLabel}
          >
            <div className={s.symbolSearchWrap}>
              <Search className={s.smallIcon} aria-hidden="true" />
              <input
                ref={searchRef}
                autoFocus
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "ArrowDown") {
                    e.preventDefault();
                    setHighlightedIndex((i) =>
                      filtered.length > 0 ? (i + 1) % filtered.length : 0,
                    );
                  } else if (e.key === "ArrowUp") {
                    e.preventDefault();
                    setHighlightedIndex((i) =>
                      filtered.length > 0
                        ? (i - 1 + filtered.length) % filtered.length
                        : 0,
                    );
                  } else if (e.key === "Enter") {
                    e.preventDefault();
                    const picked = filtered[highlightedIndex];
                    if (picked) choose(picked.token);
                  }
                }}
                placeholder="Search symbols…"
                aria-label="Search symbols"
                className={s.symbolSearchInput}
              />
            </div>
            <div className={s.symbolList} role="listbox" aria-label={ariaLabel}>
              {filtered.length === 0 ? (
                <div className={s.symbolEmpty}>No matching symbols</div>
              ) : (
                filtered.map((item, idx) => {
                  const url = resolveManaSymbolUrl(item.token);
                  const showDivider = !query.trim() && item.dividerBefore && idx > 0;
                  return (
                    <div key={item.token}>
                      {showDivider && <div className={s.symbolDivider} role="separator" />}
                      <button
                        type="button"
                        role="option"
                        aria-selected={idx === highlightedIndex}
                        data-highlighted={idx === highlightedIndex ? "true" : undefined}
                        className={s.symbolOption}
                        onMouseEnter={() => setHighlightedIndex(idx)}
                        onMouseDown={(e) => {
                          e.preventDefault();
                          choose(item.token);
                        }}
                      >
                        {url && (
                          <img
                            src={url}
                            alt=""
                            className={s.symbolOptionIcon}
                            data-invert-dark={item.invertOnDark ? "true" : undefined}
                          />
                        )}
                        <span>{item.label}</span>
                      </button>
                    </div>
                  );
                })
              )}
            </div>
          </div>,
          document.body,
        )}
    </span>
  );
}

const ManaSymbolNode = Node.create({
  name: "manaSymbol",
  group: "inline",
  inline: true,
  atom: true,
  selectable: false,

  addAttributes() {
    return {
      token: {
        default: "{C}",
        parseHTML: (element) => element.getAttribute("data-mana-token") ?? "{C}",
        renderHTML: (attributes) => ({
          "data-mana-token": String(attributes.token ?? "{C}"),
        }),
      },
    };
  },

  parseHTML() {
    return [{ tag: "img[data-mana-token]" }];
  },

  renderText({ node }) {
    return String(node.attrs.token ?? "");
  },

  renderHTML({ HTMLAttributes }) {
    const token = String(HTMLAttributes["data-mana-token"] ?? "{C}");
    const url = resolveManaSymbolUrl(token);
    if (!url) {
      return ["span", mergeAttributes(HTMLAttributes), token];
    }
    const invertDark = INVERT_ON_DARK_TOKENS.has(token);
    return [
      "img",
      mergeAttributes(HTMLAttributes, {
        src: url,
        alt: token,
        title: token,
        draggable: "false",
        class: s.richInlineSymbol,
        ...(invertDark ? { "data-invert-dark": "true" } : {}),
      }),
    ];
  },

  addInputRules() {
    return [
      new InputRule({
        find: /(\{[A-Za-z0-9/]+\})$/,
        handler: ({ state, range, match }) => {
          const canonical = normalizeManaSymbolToken(match[1] ?? "");
          if (!canonical) return;
          const node = this.type.create({ token: canonical });
          state.tr.replaceWith(range.from, range.to, node);
        },
      }),
    ];
  },

  addPasteRules() {
    return [
      new PasteRule({
        find: /(\{[A-Za-z0-9/]+\})/g,
        handler: ({ state, range, match }) => {
          const canonical = normalizeManaSymbolToken(match[1] ?? "");
          if (!canonical) return;
          const node = this.type.create({ token: canonical });
          state.tr.replaceWith(range.from, range.to, node);
        },
      }),
    ];
  },
});

export interface CardRichTextQuickInsert {
  id: string;
  label: string;
  title: string;
  apply: (currentValue: string) => string;
}

export interface CardRichTextEditorProps {
  id?: string;
  ariaLabel: string;
  value: string;
  placeholder: string;
  defaultItalic?: boolean;
  compact?: boolean;
  /** Give the text most of its pane's height, for a card's rules. */
  tall?: boolean;
  /** Defer ProseMirror instantiation until user interaction or browser idle (great for below-the-fold editors). */
  deferMount?: boolean;
  toolbarRightExtra?: ReactNode;
  quickInserts?: readonly CardRichTextQuickInsert[];
  onInsertTemplate?: () => void;
  onChange: (nextValue: string) => void;
  onFocus?: () => void;
}

export function CardRichTextEditor(
  props: CardRichTextEditorProps,
): ReactElement {
  const { deferMount = false } = props;
  const [mounted, setMounted] = useState(!deferMount);
  const autoFocusOnMountRef = useRef(false);

  useEffect(() => {
    if (mounted) return;
    let cancelled = false;
    const activate = () => {
      if (!cancelled) setMounted(true);
    };
    const ric = (
      window as unknown as {
        requestIdleCallback?: (cb: () => void, opts?: { timeout: number }) => number;
        cancelIdleCallback?: (id: number) => void;
      }
    ).requestIdleCallback;
    if (typeof ric === "function") {
      const id = ric(activate, { timeout: 600 });
      return () => {
        cancelled = true;
        (
          window as unknown as { cancelIdleCallback?: (id: number) => void }
        ).cancelIdleCallback?.(id);
      };
    }
    const timer = window.setTimeout(activate, 350);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [mounted]);

  if (!mounted) {
    const plainPreview = stripCardRichMarkup(props.value).trim();
    return (
      <div
        className={s.richEditorShell}
        onPointerEnter={() => setMounted(true)}
        onMouseDown={() => {
          autoFocusOnMountRef.current = true;
          setMounted(true);
        }}
      >
        <div
          className={s.richEditorToolbar}
          role="toolbar"
          aria-label={`${props.ariaLabel} formatting`}
        >
          <div className={s.richToolbarGroup}>
            <button type="button" className={s.richToolBtn} aria-label="Bold" disabled>
              <Bold className={s.richToolIcon} strokeWidth={2.2} aria-hidden="true" />
            </button>
            <button type="button" className={s.richToolBtn} aria-label="Italic" disabled>
              <Italic className={s.richToolIcon} strokeWidth={2.1} aria-hidden="true" />
            </button>
          </div>
        </div>
        <div
          id={props.id}
          role="textbox"
          aria-label={props.ariaLabel}
          tabIndex={0}
          className={[
            s.richEditorContent,
            props.compact ? s.richEditorContentCompact : "",
            props.tall ? s.richEditorContentTall : "",
            props.defaultItalic ? s.richEditorItalic : "",
          ]
            .filter(Boolean)
            .join(" ")}
          style={
            plainPreview
              ? { whiteSpace: "pre-wrap" }
              : { opacity: 0.48, whiteSpace: "pre-wrap" }
          }
          onFocus={() => {
            autoFocusOnMountRef.current = true;
            setMounted(true);
          }}
        >
          {plainPreview || props.placeholder}
        </div>
      </div>
    );
  }

  return (
    <CardRichTextEditorMounted
      {...props}
      autoFocusOnMount={autoFocusOnMountRef.current}
      onConsumeAutoFocus={() => {
        autoFocusOnMountRef.current = false;
      }}
    />
  );
}

function CardRichTextEditorMounted({
  id,
  ariaLabel,
  value,
  placeholder,
  defaultItalic = false,
  compact = false,
  tall = false,
  autoFocusOnMount = false,
  onConsumeAutoFocus,
  toolbarRightExtra,
  quickInserts,
  onInsertTemplate,
  onChange,
  onFocus,
}: CardRichTextEditorProps & {
  autoFocusOnMount?: boolean;
  onConsumeAutoFocus?: () => void;
}): ReactElement {
  const lastEmittedRef = useRef<string>(value);
  const placeholderRef = useRef<string>(placeholder);
  const onChangeRef = useRef(onChange);
  const onFocusRef = useRef(onFocus);
  placeholderRef.current = placeholder;
  onChangeRef.current = onChange;
  onFocusRef.current = onFocus;

  const initialContent = useMemo(() => markupToTipTapDoc(value), []);

  const editor = useEditor({
    extensions: [
      StarterKit.configure({
        heading: false,
        codeBlock: false,
        blockquote: false,
        orderedList: false,
        code: false,
        strike: false,
      }),
      ManaSymbolNode,
      Placeholder.configure({
        placeholder: () => placeholderRef.current,
      }),
    ],
    content: initialContent,
    editorProps: {
      attributes: {
        ...(id ? { id } : {}),
        "aria-label": ariaLabel,
        class: [
          s.richEditorContent,
          compact ? s.richEditorContentCompact : "",
          tall ? s.richEditorContentTall : "",
          defaultItalic ? s.richEditorItalic : "",
        ]
          .filter(Boolean)
          .join(" "),
      },
    },
    onUpdate: ({ editor: activeEditor }) => {
      const next = tiptapDocToMarkup(activeEditor.getJSON());
      lastEmittedRef.current = next;
      onChangeRef.current(next);
    },
    onFocus: () => {
      onFocusRef.current?.();
    },
  });

  // Sync external value changes (switching cards, switching faces, switching printings).
  useEffect(() => {
    if (!editor) return;
    if (value === lastEmittedRef.current) return;
    lastEmittedRef.current = value;
    editor.commands.setContent(markupToTipTapDoc(value), { emitUpdate: false });
  }, [editor, value]);

  // Refresh TipTap placeholder decoration when layout or active face changes.
  useEffect(() => {
    if (!editor) return;
    editor.view.dispatch(editor.state.tr);
  }, [editor, placeholder]);

  const didAutoFocusRef = useRef(false);
  useEffect(() => {
    if (!editor || !autoFocusOnMount || didAutoFocusRef.current) return;
    didAutoFocusRef.current = true;
    onConsumeAutoFocus?.();
    editor.commands.focus("end");
  }, [editor, autoFocusOnMount, onConsumeAutoFocus]);

  const insertSymbol = (token: string) => {
    if (!editor) return;
    editor
      .chain()
      .focus(editor.isFocused ? undefined : "end")
      .insertContent({ type: "manaSymbol", attrs: { token } })
      .run();
  };

  const applyQuickInsert = (item: CardRichTextQuickInsert) => {
    if (!editor) return;
    const next = item.apply(lastEmittedRef.current);
    lastEmittedRef.current = next;
    editor.commands.setContent(markupToTipTapDoc(next), { emitUpdate: false });
    editor.commands.focus("end");
    onChangeRef.current(next);
  };

  const hasQuickActions = Boolean(
    (quickInserts && quickInserts.length > 0) || onInsertTemplate,
  );

  return (
    <div className={s.richEditorShell}>
      <div
        className={s.richEditorToolbar}
        role="toolbar"
        aria-label={`${ariaLabel} formatting`}
      >
        <div className={s.richToolbarGroup}>
          <button
            type="button"
            className={s.richToolBtn}
            data-active={editor?.isActive("bold") ? "true" : undefined}
            title="Bold (Ctrl+B)"
            aria-label="Bold"
            aria-pressed={editor?.isActive("bold") ?? false}
            onMouseDown={keepCaret}
            onClick={() => {
              editor?.chain().focus().toggleBold().run();
            }}
          >
            <Bold className={s.richToolIcon} strokeWidth={2.2} aria-hidden="true" />
          </button>
          <button
            type="button"
            className={s.richToolBtn}
            data-active={editor?.isActive("italic") ? "true" : undefined}
            title="Italic (Ctrl+I)"
            aria-label="Italic"
            aria-pressed={editor?.isActive("italic") ?? false}
            onMouseDown={keepCaret}
            onClick={() => {
              editor?.chain().focus().toggleItalic().run();
            }}
          >
            <Italic className={s.richToolIcon} strokeWidth={2.1} aria-hidden="true" />
          </button>
          <button
            type="button"
            className={s.richToolBtn}
            data-active={editor?.isActive("bulletList") ? "true" : undefined}
            title="Bulleted list"
            aria-label="Bulleted list"
            aria-pressed={editor?.isActive("bulletList") ?? false}
            onMouseDown={keepCaret}
            onClick={() => {
              editor?.chain().focus().toggleBulletList().run();
            }}
          >
            <List className={s.richToolIcon} aria-hidden="true" />
          </button>
          <button
            type="button"
            className={s.richToolBtn}
            title="Insert divider"
            aria-label="Insert divider"
            onMouseDown={keepCaret}
            onClick={() => {
              editor?.chain().focus().setHorizontalRule().run();
            }}
          >
            <svg
              className={s.richToolIcon}
              viewBox="0 0 17 16"
              fill="none"
              aria-hidden="true"
            >
              <path
                d="M0.5 8 L8.5 6.9 L16.5 8 L8.5 9.1 Z"
                fill="currentColor"
              />
            </svg>
          </button>
          <span className={s.richToolbarSep} aria-hidden="true" />
          <SymbolPickerPopover
            ariaLabel={`Insert symbol into ${ariaLabel}`}
            items={RULES_TEXT_PICKER_SYMBOLS}
            align="start"
            onSelect={(sym) => insertSymbol(sym)}
            renderTrigger={({ open, onClick, buttonRef }) => (
              <button
                ref={buttonRef}
                type="button"
                className={s.richSymbolTrigger}
                aria-expanded={open}
                aria-haspopup="dialog"
                onClick={onClick}
              >
                <Plus className={s.smallIcon} aria-hidden="true" />
                <span>Symbol</span>
              </button>
            )}
          />
          {hasQuickActions && (
            <>
              <span className={s.richToolbarSep} aria-hidden="true" />
              {quickInserts?.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className={s.richSymbolTrigger}
                  title={item.title}
                  onMouseDown={keepCaret}
                  onClick={() => {
                    applyQuickInsert(item);
                  }}
                >
                  {!/^[+\-\u22120-9]/.test(item.label) && (
                    <Plus className={s.smallIcon} aria-hidden="true" />
                  )}
                  <span>{item.label}</span>
                </button>
              ))}
              {onInsertTemplate && (
                <button
                  type="button"
                  className={s.richSymbolTrigger}
                  title="Fill with a starter example for this layout"
                  onMouseDown={keepCaret}
                  onClick={() => {
                    onInsertTemplate();
                  }}
                >
                  <span>Template</span>
                </button>
              )}
            </>
          )}
        </div>
        <div className={s.richToolbarGroup}>
          {toolbarRightExtra && (
            <>
              {toolbarRightExtra}
              <span className={s.richToolbarSep} aria-hidden="true" />
            </>
          )}
          <button
            type="button"
            className={s.richToolBtn}
            disabled={!editor?.can().undo()}
            title="Undo (Ctrl+Z)"
            aria-label="Undo"
            onMouseDown={keepCaret}
            onClick={() => {
              editor?.chain().focus().undo().run();
            }}
          >
            <Undo2 className={s.richToolIcon} strokeWidth={2} aria-hidden="true" />
          </button>
          <button
            type="button"
            className={s.richToolBtn}
            disabled={!editor?.can().redo()}
            title="Redo (Ctrl+Shift+Z)"
            aria-label="Redo"
            onMouseDown={keepCaret}
            onClick={() => {
              editor?.chain().focus().redo().run();
            }}
          >
            <Redo2 className={s.richToolIcon} strokeWidth={2} aria-hidden="true" />
          </button>
        </div>
      </div>
      <EditorContent editor={editor} />
    </div>
  );
}

export function ManaCostEditor({
  id,
  ariaLabel = "Mana cost",
  value,
  placeholder = "{2}{W}{U}",
  onChange,
  onFocus,
}: {
  id?: string;
  ariaLabel?: string;
  value: string;
  placeholder?: string;
  onChange: (nextValue: string) => void;
  onFocus?: () => void;
}): ReactElement {
  const lastEmittedRef = useRef<string>(value);
  const onChangeRef = useRef(onChange);
  const onFocusRef = useRef(onFocus);
  onChangeRef.current = onChange;
  onFocusRef.current = onFocus;

  const initialContent = useMemo(() => manaCostToTipTapDoc(value), []);

  const editor = useEditor({
    extensions: [
      StarterKit.configure({
        heading: false,
        codeBlock: false,
        blockquote: false,
        orderedList: false,
        bulletList: false,
        horizontalRule: false,
        hardBreak: false,
        bold: false,
        italic: false,
        code: false,
        strike: false,
      }),
      ManaSymbolNode,
      Placeholder.configure({
        placeholder,
      }),
    ],
    content: initialContent,
    editorProps: {
      attributes: {
        ...(id ? { id } : {}),
        "aria-label": ariaLabel,
        class: s.manaCostContent,
      },
      handleKeyDown: (_view, event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          return true;
        }
        return false;
      },
      handlePaste: (view, event) => {
        const plain = event.clipboardData?.getData("text/plain")?.trim();
        if (!plain) return false;
        const normalized = normalizeShorthandManaCost(plain.replace(/\r?\n/g, ""));
        const tokens = Array.from(
          normalized.matchAll(/\{([^}]+)\}/g),
          (m) => m[1]?.trim() ?? "",
        ).filter(Boolean);
        if (tokens.length === 0) return false;
        const nodeType = view.state.schema.nodes["manaSymbol"];
        if (!nodeType) return false;
        event.preventDefault();
        const nodes = tokens.map((token) => nodeType.create({ token }));
        const { from, to } = view.state.selection;
        let tr = view.state.tr.delete(from, to);
        let pos = from;
        for (const node of nodes) {
          tr = tr.insert(pos, node);
          pos += node.nodeSize;
        }
        view.dispatch(tr.scrollIntoView());
        return true;
      },
    },
    onUpdate: ({ editor: activeEditor }) => {
      const next = tiptapDocToMarkup(activeEditor.getJSON()).replace(/\r?\n/g, "");
      lastEmittedRef.current = next;
      onChangeRef.current(next);
    },
    onFocus: () => {
      onFocusRef.current?.();
    },
    onBlur: ({ editor: activeEditor }) => {
      const raw = tiptapDocToMarkup(activeEditor.getJSON()).replace(/\r?\n/g, "");
      const normalized = normalizeShorthandManaCost(raw);
      if (normalized !== raw) {
        lastEmittedRef.current = normalized;
        activeEditor.commands.setContent(manaCostToTipTapDoc(normalized), {
          emitUpdate: false,
        });
        onChangeRef.current(normalized);
      }
    },
  });

  useEffect(() => {
    if (!editor) return;
    if (value === lastEmittedRef.current) return;
    lastEmittedRef.current = value;
    editor.commands.setContent(manaCostToTipTapDoc(value), {
      emitUpdate: false,
    });
  }, [editor, value]);

  const insertSymbol = (token: string) => {
    if (!editor) return;
    editor
      .chain()
      .focus(editor.isFocused ? undefined : "end")
      .insertContent({ type: "manaSymbol", attrs: { token } })
      .run();
  };

  return (
    <div className={s.manaCostShell}>
      <div className={s.manaCostEditorWrap}>
        <EditorContent editor={editor} />
      </div>
      <SymbolPickerPopover
        ariaLabel="Insert mana symbol"
        items={MANA_COST_PICKER_SYMBOLS}
        align="end"
        onSelect={(sym) => insertSymbol(sym)}
        renderTrigger={({ open, onClick, buttonRef }) => (
          <button
            ref={buttonRef}
            type="button"
            className={s.manaCostAddBtn}
            aria-label="Insert mana symbol"
            title="Insert mana symbol"
            aria-expanded={open}
            aria-haspopup="dialog"
            onClick={onClick}
          >
            <Plus className={s.smallIcon} aria-hidden="true" />
          </button>
        )}
      />
    </div>
  );
}
