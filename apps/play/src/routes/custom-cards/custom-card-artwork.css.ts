import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import {
  actions as paneActions,
  narrow,
  short,
  showcase as chamber,
  split as panes,
  splitShell,
} from "../../components/stage-dialog.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

export const dialog = style([
  splitShell,
  {
    selectors: {
      '&&[data-presentation="dialog"]': { width: "min(980px, 92vw)" },
    },
  },
]);

export const split = style([
  panes,
  {
    gridTemplateColumns: "minmax(0, 1.5fr) minmax(0, 1fr)",
    minHeight: "460px",
    "@media": {
      [narrow]: {
        gridTemplateColumns: "minmax(0, 1fr)",
        minHeight: "auto",
      },
      [short]: { minHeight: "auto" },
    },
  },
]);

export const showcase = style([
  chamber,
  {
    padding: "32px",
    "@media": {
      // Starts below the floating close button.
      [narrow]: { padding: "62px 18px 22px" },
      [short]: { padding: "16px 20px" },
    },
  },
]);

const reveal = `opacity ${m.duration.feedback}s ${cssEase(m.ease.arrive)}`;
const third = (direction: string) => {
  const line = tint(t.ink.primary, 26);
  return `linear-gradient(${direction}, transparent calc(33.33% - 0.5px), ${line} calc(33.33% - 0.5px), ${line} calc(33.33% + 0.5px), transparent calc(33.33% + 0.5px), transparent calc(66.66% - 0.5px), ${line} calc(66.66% - 0.5px), ${line} calc(66.66% + 0.5px), transparent calc(66.66% + 0.5px))`;
};

/** The card's art window at its printed proportions. Dragging moves the art in it. */
export const frame = style({
  position: "relative",
  zIndex: 2,
  width: "100%",
  aspectRatio: "894 / 654",
  overflow: "hidden",
  borderRadius: t.radius.md,
  background: t.glass.opaque,
  boxShadow: t.shadow.panel,
  cursor: "grab",
  touchAction: "none",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&:active": { cursor: "grabbing" },
    '&[data-applying="true"]': { cursor: "default" },
    "&:focus-visible": {
      outline: `${t.ring.line} solid ${t.color.focus}`,
      outlineOffset: "3px",
    },
    "&::before": {
      content: '""',
      position: "absolute",
      zIndex: 1,
      inset: 0,
      background: [third("to right"), third("to bottom")].join(", "),
      opacity: 0,
      pointerEvents: "none",
    },
    "&:active::before, &:focus-visible::before": { opacity: 1 },
    '&[data-applying="true"]::before': { opacity: 0 },
    "&::after": {
      content: '""',
      position: "absolute",
      zIndex: 2,
      inset: 0,
      borderRadius: "inherit",
      boxShadow: `inset 0 0 0 1px ${tint(t.ink.gold, 42)}`,
      pointerEvents: "none",
    },
  },
  "@media": {
    [short]: { width: "min(100%, 82dvh)" },
    [standardMotion]: {
      selectors: { "&::before": { transition: reveal } },
    },
  },
});
export const art = style({
  position: "absolute",
  maxWidth: "none",
  objectFit: "cover",
  pointerEvents: "none",
});

/** These labels are long, so they stack even where a short pane would pair them. */
export const actions = style([
  paneActions,
  { "@media": { [short]: { flexDirection: "column" } } },
]);

export const action = style({
  flexShrink: 0,
  width: "100%",
  selectors: { "&&": { paddingInline: t.space.sm, whiteSpace: "nowrap" } },
  "@media": {
    [short]: { selectors: { "&&": { gap: t.space.xs, fontSize: t.type.sm } } },
  },
});

export const heading = style({ display: "grid", gap: "6px" });
export const hint = style({
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
});

export const zoom = style({
  display: "grid",
  gap: "10px",
  marginBlock: "auto",
  "@media": { [narrow]: { marginBlock: 0 }, [short]: { marginBlock: 0 } },
});
export const zoomHead = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
});
export const zoomValue = style({
  color: t.ink.gold,
  fontVariantNumeric: "tabular-nums",
});
