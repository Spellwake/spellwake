import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { cssEase, motionLanguage as m } from "../lib/motion";

const short = "(min-width: 601px) and (max-height: 470px)";
const feedback = `${m.duration.feedback}s ${cssEase(m.ease.arrive)}`;
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

/**
 * The Play dialog's two tones for a task with a single column: a dark chamber
 * names the task, and the lighter surface below it holds the work.
 */
export const shell = style({
  selectors: {
    "&&": {
      background: stage.shellBg,
      borderColor: stage.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    '&&[data-presentation="dialog"]': {
      width: "min(520px, 92vw)",
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
    '&&[data-presentation="dialog"][data-size="compact"]': {
      width: "min(460px, 92vw)",
    },
    // The handle sits on the chamber and the safe area on the surface.
    '&&[data-presentation="drawer"]': {
      background: `linear-gradient(${stage.showcaseBg} 50%, ${stage.controlsBg} 50%)`,
    },
  },
});
globalStyle(`${shell}:not([data-chrome="bare"]) > header`, {
  padding: "24px 20px 20px 28px",
  background: `radial-gradient(ellipse 64% 86% at 14% 100%, ${tint(t.ink.gold, 9)}, transparent), ${stage.showcaseBg}`,
  "@media": { [short]: { paddingBlock: "14px 12px" } },
});
// A drawer that can't be dismissed has no handle above its chamber.
globalStyle(`${shell}[data-presentation="drawer"] > header:first-child`, {
  borderRadius: "19px 19px 0 0",
});
globalStyle(`${shell} > [data-dialog-body]`, {
  padding: "24px 28px",
  background: stage.controlsBg,
  "@media": { [short]: { paddingBlock: "16px" } },
});
globalStyle(`${shell} > footer`, {
  padding: "20px 28px 24px",
  background: stage.controlsBg,
  "@media": { [short]: { paddingBlock: "12px 14px" } },
});

const eyebrowType = {
  color: t.ink.gold,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
} as const;
export const eyebrow = style(eyebrowType);
/** Passed as a title badge, which the wrapping title row lifts above the title. */
export const titleEyebrow = style({
  ...eyebrowType,
  order: -1,
  flex: "1 0 100%",
});

/** Footer actions. The primary takes the room its alternatives leave. */
export const primaryAction = style({ flex: "1 1 auto" });
export const secondaryAction = style({ flex: "0 1 auto" });

export const stack = style({
  display: "flex",
  flexDirection: "column",
  gap: "22px",
  minWidth: 0,
});
export const field = style({
  display: "flex",
  flexDirection: "column",
  gap: "9px",
  minWidth: 0,
});
export const label = style({
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
});
export const optional = style({ color: t.ink.muted, fontWeight: 400 });

/** The sentence a dialog exists to say. */
export const lead = style({
  margin: 0,
  color: t.ink.secondary,
  font: `400 ${t.type.md}/1.5 ${t.font.face}`,
  overflowWrap: "anywhere",
  textWrap: "pretty",
});
globalStyle(`${lead} strong`, { color: t.ink.primary, fontWeight: 600 });
export const note = style({
  margin: 0,
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  textWrap: "pretty",
});

/** A recessed glass surface for what the task is about. */
export const well = style({
  minWidth: 0,
  padding: "18px 20px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
});

/** Multiline companion to the shared text field. */
export const textarea = style({
  boxSizing: "border-box",
  display: "block",
  width: "100%",
  minHeight: "116px",
  padding: "13px 16px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.fieldEdge}`,
  backgroundColor: t.color.field,
  color: t.ink.primary,
  font: `400 ${t.type.sm}/1.5 ${t.font.face}`,
  resize: "vertical",
  outline: "none",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  selectors: {
    "&::placeholder": { color: t.ink.muted, opacity: 1 },
    "&:focus-visible": {
      borderColor: t.ink.gold,
      boxShadow: `0 0 0 2px ${tint(t.ink.gold, 18)}`,
    },
    "&:disabled": { opacity: 0.55 },
  },
  "@media": {
    [standardMotion]: {
      transition: `border-color ${feedback}, box-shadow ${feedback}`,
    },
    // Smaller text makes a phone zoom the page when the field takes focus.
    "(pointer: coarse)": { fontSize: `max(16PX, ${t.type.sm})` },
    "(forced-colors: active)": {
      selectors: { "&:focus-visible": { outline: "2px solid Highlight" } },
    },
    [short]: { minHeight: "84px" },
  },
});
