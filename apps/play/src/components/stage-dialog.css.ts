import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

/**
 * The obsidian stage that library dialogs share with Play: a dark chamber for
 * the thing being worked on, beside or above the quieter pane that acts on it.
 */
export const narrow = "(max-width: 600px)";
/** A phone on its side. Two panes still fit across, but the height runs out. */
export const short = "(min-width: 601px) and (max-height: 470px)";

const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

/** Opaque two-tone shell. Use alone for a titled dialog with its own footer. */
export const shell = style({
  selectors: {
    "&&": {
      background: stage.shellBg,
      borderColor: stage.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    '&&[data-presentation="dialog"]': {
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
  },
});

/** A titled dialog whose chamber runs edge to edge between header and footer. */
export const chamberShell = style([shell, {}]);
globalStyle(`${chamberShell} > [data-dialog-body]`, { padding: 0 });

/** A bare dialog split into a chamber and a control pane. */
export const splitShell = style([shell, {}]);
globalStyle(`${splitShell} > [data-dialog-body]`, {
  padding: 0,
  overflow: "hidden",
  "@media": {
    [narrow]: { overflowY: "auto" },
    [short]: { overflowY: "auto" },
  },
});

export const split = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)",
  "@media": {
    [narrow]: { gridTemplateColumns: "minmax(0, 1fr)" },
  },
});

/** The dark side of a split, closed by a tapered slit toward the controls. */
export const showcase = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  minWidth: 0,
  overflow: "hidden",
  background: stage.showcaseFallbackBg,
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      zIndex: 4,
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": {
    [narrow]: {
      selectors: {
        "&::after": {
          top: "auto",
          bottom: 0,
          left: "4px",
          right: "4px",
          width: "auto",
          height: "1px",
          background: dividerTokens.cutX,
        },
      },
    },
    // The subject stays in view while the controls beside it scroll.
    [short]: { position: "sticky", top: 0, maxHeight: "calc(100dvh - 44PX)" },
  },
});

export const glow = style({
  position: "absolute",
  zIndex: 1,
  inset: 0,
  background: `radial-gradient(ellipse 58% 52% at 50% 46%, ${tint(t.ink.gold, 15)}, ${tint(t.ink.gold, 5)} 52%, transparent)`,
  pointerEvents: "none",
});

export const controls = style({
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  minWidth: 0,
  minHeight: 0,
  padding: "28px 30px",
  background: stage.controlsBg,
  "@media": {
    [narrow]: { padding: "20px 22px 22px", gap: "18px" },
    [short]: { padding: "18px 24px", gap: "14px" },
  },
});

export const title = style({
  // Clear of the close button that floats in this corner.
  paddingInlineEnd: "40px",
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
});

/** Short fixed vocabulary only. Names a player wrote keep their own case. */
export const eyebrow = style({
  color: t.ink.gold,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
});

/** The pane's actions, primary first. They stay in reach while a phone scrolls. */
export const actions = style([
  dividerTop,
  {
    display: "flex",
    flexDirection: "column",
    gap: "10px",
    marginTop: "auto",
    paddingTop: "20px",
    "@media": {
      [narrow]: {
        position: "sticky",
        zIndex: 3,
        bottom: 0,
        marginBottom: "-22px",
        paddingBlock: "16px 22px",
        background: stage.controlsBg,
      },
      [short]: {
        position: "sticky",
        zIndex: 3,
        bottom: 0,
        flexDirection: "row-reverse",
        marginBottom: "-18px",
        paddingBlock: "12px 18px",
        background: stage.controlsBg,
      },
    },
  },
]);
export const action = style({
  width: "100%",
  "@media": { [short]: { flex: 1, width: "auto" } },
});

/** Footer buttons share the width on a phone. */
export const footerAction = style({
  minWidth: "132px",
  "@media": { [narrow]: { flex: "1 1 0", minWidth: 0 } },
});

/** The dark well a list, a file or a card sits in. */
export const chamber = style([
  dividerTop,
  {
    display: "flex",
    flexDirection: "column",
    height: "clamp(150PX, 42dvh, 380px)",
    background: stage.showcaseFallbackBg,
  },
]);

/** Plain card list filling its chamber, read or edited in place. */
export const listText = style({
  display: "block",
  flex: "1 1 0",
  width: "100%",
  minHeight: 0,
  boxSizing: "border-box",
  margin: 0,
  resize: "none",
  padding: "20px 22px",
  border: 0,
  background: "transparent",
  color: t.ink.primary,
  // A smaller field makes iOS zoom the page when it takes focus.
  font: `400 max(${t.type.sm}, 16PX)/1.6 ${t.font.mono}`,
  outline: "2px solid transparent",
  outlineOffset: "-2px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  selectors: {
    "&::placeholder": { color: t.ink.quiet },
    "&:focus-visible": { boxShadow: `inset 0 0 0 1px ${tint(t.ink.gold, 32)}` },
  },
});
