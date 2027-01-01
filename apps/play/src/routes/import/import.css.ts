import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import {
  chamber,
  chamberShell,
  eyebrow,
  narrow,
} from "../../components/stage-dialog.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

const feedback = `${m.duration.feedback}s ${cssEase(m.ease.arrive)}`;

/** Import deck, Import cube and Import card. */
export const shell = style([
  chamberShell,
  {
    selectors: {
      '&&[data-presentation="dialog"]': { width: "min(680px, 92vw)" },
    },
  },
]);
// The source tabs follow the title directly, so the only rule is the chamber's.
globalStyle(`${shell}:has([data-import-source]) > header`, {
  paddingBottom: "6px",
});
globalStyle(`${shell}:has([data-import-source]) > header::after`, {
  display: "none",
});

/** Each tab pads its own label, which lines it up with the title above. */
export const sources = style({ display: "flex", paddingInline: "10px" });

export const panel = style([chamber, {}]);

export const linkForm = style({
  display: "flex",
  flex: 1,
  flexDirection: "column",
  justifyContent: "center",
  width: "min(100%, 520px)",
  marginInline: "auto",
  padding: "24px",
});

/** Where a file is dropped or chosen. It lights when a file is held over it. */
export const drop = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flex: "1 1 0",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  minHeight: 0,
  padding: "28px",
  overflow: "hidden",
  textAlign: "center",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      zIndex: -1,
      inset: 0,
      background: `radial-gradient(ellipse 52% 62% at 50% 46%, ${tint(t.ink.gold, 14)}, transparent)`,
      opacity: 0.55,
      pointerEvents: "none",
    },
    "&::after": {
      content: '""',
      position: "absolute",
      inset: "14px",
      border: `1px dashed ${t.color.formEdge}`,
      borderRadius: t.radius.md,
      pointerEvents: "none",
    },
    '&[data-over="true"]::before': { opacity: 1 },
    '&[data-over="true"]::after': {
      borderColor: t.ink.gold,
      borderStyle: "solid",
    },
    '&[aria-invalid="true"]::after': { borderColor: t.status.dangerBorder },
  },
  "@media": {
    "(max-height: 470px)": { padding: "16px" },
    [standardMotion]: {
      selectors: {
        "&::before": { transition: `opacity ${feedback}` },
        "&::after": { transition: `border-color ${feedback}` },
      },
    },
  },
});

/** The whole chamber is the button when a card is chosen. */
export const dropClickable = style([
  drop,
  {
    cursor: "pointer",
    outline: "none",
    selectors: {
      "&:hover:not([aria-disabled='true'])::before": { opacity: 1 },
      "&:hover:not([aria-disabled='true'])::after": {
        borderColor: tint(t.ink.gold, 55),
      },
      "&:focus-visible::after": {
        border: `2px solid ${t.color.focus}`,
      },
      // A card on the stage needs no outline around it.
      "&[data-staged='true']:not([data-over='true']):not(:focus-visible):not(:hover)::after":
        { borderColor: "transparent" },
      "&[aria-disabled='true']": { cursor: "default" },
      '&[data-scanning="true"]': { cursor: "progress" },
    },
  },
]);

const uploadFloat = keyframes({
  "0%, 100%": { transform: "translateY(0)" },
  "50%": { transform: "translateY(-3px)" },
});

/** Ring that holds the upload arrow, or the check once a file is in. */
export const medallion = style({
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  width: "66px",
  height: "66px",
  marginBottom: "8px",
  borderRadius: t.radius.pill,
  border: `1px solid ${tint(t.ink.gold, 34)}`,
  background: tint(t.ink.gold, 9),
  color: t.ink.gold,
  selectors: {
    '&[data-ready="true"]': {
      borderColor: tint(t.ink.goldBright, 62),
      background: tint(t.ink.gold, 18),
      color: t.ink.goldBright,
    },
  },
  "@media": {
    "(max-height: 470px)": { display: "none" },
    [standardMotion]: {
      transition: `border-color ${feedback}, background-color ${feedback}, color ${feedback}`,
    },
  },
});
globalStyle(`${medallion} svg`, { width: "26px", height: "26px" });
globalStyle(
  `${dropClickable}:hover:not([aria-disabled='true']) ${medallion} svg, ${drop}[data-over='true'] ${medallion} svg`,
  {
    "@media": {
      [standardMotion]: {
        animation: `${uploadFloat} 1.4s ease-in-out infinite`,
      },
    },
  },
);

const scanSweep = keyframes({
  "0%": { transform: "translateY(-12%)", opacity: 0.75 },
  "50%": { transform: "translateY(102%)", opacity: 1 },
  "100%": { transform: "translateY(-12%)", opacity: 0.75 },
});
const bracketPulse = keyframes({
  "0%, 100%": { opacity: 0.55 },
  "50%": { opacity: 1 },
});

// The card and its caption stand in front of the blurred picture behind them.
const foreground = style({ position: "relative", zIndex: 2 });

export const scanFrameWrap = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  flexShrink: 1,
  minHeight: 0,
  marginBottom: "10px",
});

export const scanFrame = style({
  position: "relative",
  height: "min(224px, 24dvh)",
  minHeight: "84PX",
  aspectRatio: "5 / 7",
  overflow: "hidden",
  borderRadius: t.radius.md,
  border: `1px solid ${tint(t.ink.gold, 42)}`,
  background: t.glass.opaque,
  boxShadow: t.shadow.card,
});

export const scanThumb = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  selectors: {
    '&[data-scanning="true"]': { filter: "brightness(0.84) contrast(1.06)" },
  },
  "@media": { [standardMotion]: { transition: "filter 260ms ease" } },
});

export const scanBeam = style({
  position: "absolute",
  inset: "0 0 auto 0",
  height: "44%",
  pointerEvents: "none",
  background: `linear-gradient(180deg, transparent, ${tint(t.ink.gold, 24)} 78%, ${tint(t.ink.goldBright, 92)} 98%, ${t.ink.goldBright})`,
  boxShadow: `0 4px 16px ${tint(t.ink.goldBright, 45)}`,
  "@media": {
    [standardMotion]: {
      animation: `${scanSweep} 2.1s cubic-bezier(0.45, 0, 0.55, 1) infinite`,
    },
  },
});

const bracket = (direction: string, position: string) =>
  `linear-gradient(${direction}, ${t.ink.gold} 2px, transparent 2px) ${position} / 14px 14px no-repeat`;
export const scanReticle = style({
  position: "absolute",
  inset: "-7px",
  pointerEvents: "none",
  background: [
    bracket("to right", "0 0"),
    bracket("to bottom", "0 0"),
    bracket("to left", "100% 0"),
    bracket("to bottom", "100% 0"),
    bracket("to right", "0 100%"),
    bracket("to top", "0 100%"),
    bracket("to left", "100% 100%"),
    bracket("to top", "100% 100%"),
  ].join(", "),
  "@media": {
    [standardMotion]: {
      animation: `${bracketPulse} 1.8s ease-in-out infinite`,
    },
  },
});

export const dropTitle = style([
  foreground,
  {
    margin: 0,
    maxWidth: "100%",
    color: t.ink.primary,
    font: `500 ${t.type.xl}/1.22 ${t.font.display}`,
    letterSpacing: "-0.01em",
    textWrap: "balance",
    overflowWrap: "anywhere",
    "@media": { [narrow]: { fontSize: t.type.lg } },
  },
]);

export const dropSource = style([foreground, eyebrow, { margin: 0 }]);

export const dropTypes = style([
  foreground,
  {
    margin: 0,
    maxWidth: "100%",
    color: t.ink.muted,
    font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
    overflowWrap: "anywhere",
  },
]);

export const chooseAction = style({ flexShrink: 0, marginTop: "12px" });

/** The real file input, kept for the system chooser and never drawn. */
export const hiddenInput = style({
  position: "absolute",
  width: "1px",
  height: "1px",
  opacity: 0,
  pointerEvents: "none",
});

/** A card needs more height than a list, so its chamber is taller. */
export const cardPanel = style([
  panel,
  { height: "clamp(180PX, 51dvh, 440px)" },
]);
