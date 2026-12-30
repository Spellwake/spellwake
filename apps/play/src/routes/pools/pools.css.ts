import { dividerTokens } from "@spellwake/ui/dividers";
import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import {
  controlMotion,
  cssEase,
  motionLanguage,
  standardMotion,
} from "@spellwake/ui/motion";
export const stack = style({
  display: "grid",
  gap: 16,
  minWidth: 0,
  gridTemplateColumns: "minmax(0,1fr)",
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  color: t.ink.primary,
});
export const row = style({
  display: "flex",
  alignItems: "center",
  gap: 10,
  flexWrap: "wrap",
  minWidth: 0,
});
export const pair = style({
  display: "grid",
  gap: 14,
  gridTemplateColumns: "repeat(2,minmax(0,1fr))",
  "@media": { "(max-width: 540px)": { gridTemplateColumns: "1fr" } },
});
export const line = style([
  row,
  {
    justifyContent: "space-between",
    borderTop: "1px solid transparent",
    borderImage: dividerTokens.cutX + " 1",
    paddingBlock: 12,
  },
]);
export const hint = style({
  fontSize: t.type.sm,
  color: t.ink.muted,
  overflowWrap: "anywhere",
});
export const input = style({
  background: "rgba(9,13,20,.68)",
  border: "1px solid rgba(215,183,124,.3)",
  borderRadius: 6,
  colorScheme: "dark",
  color: t.ink.primary,
  padding: "8px 10px",
  font: "inherit",
  minWidth: 0,
  width: "100%",
  boxSizing: "border-box",
  ":focus-visible": { outline: `2px solid ${t.color.focus}` },
});
export const field = style({
  display: "grid",
  gap: 6,
  minWidth: 0,
  color: t.ink.secondary,
});
export const error = style({ color: "#ffb5aa", overflowWrap: "anywhere" });

const phone = "(max-width: 740px)";
const rule = `1px solid ${t.color.edge}`;
export const dialog = style({
  selectors: { "&[data-size=wide]": { width: 960 } },
});
export const split = style({
  display: "grid",
  gridTemplateColumns: "minmax(0,1fr) minmax(0,1.08fr)",
  gap: 26,
  "@media": { [phone]: { gridTemplateColumns: "minmax(0,1fr)", gap: 14 } },
});
export const portrait = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  position: "relative",
  isolation: "isolate",
  overflow: "hidden",
  borderRadius: 12,
  minHeight: 370,
  background: "#0c1017",
  boxShadow: "inset 0 0 0 1px #ffffff12",
  "@media": { [phone]: { minHeight: 205 } },
});
export const sky = style({
  position: "absolute",
  inset: 0,
  backgroundSize: "cover",
  backgroundPosition: "center",
  filter: "blur(8px)",
  opacity: 0.52,
  zIndex: -2,
});
globalStyle(`${portrait}::after`, {
  content: '""',
  position: "absolute",
  inset: 0,
  zIndex: -1,
  background:
    "linear-gradient(to top,#0c1017 0%,#0c1017dd 22%,#0c101733 75%),radial-gradient(ellipse,transparent,#080a1099)",
});
const fanTransition = `${motionLanguage.duration.marker}s ${cssEase(motionLanguage.ease.arrive)}`;
const pressTransition = `${controlMotion.feedback}s ${cssEase(motionLanguage.ease.arrive)}`;

export const fan = style({
  position: "relative",
  width: "35%",
  maxWidth: 144,
  aspectRatio: "5/7",
  display: "grid",
  placeItems: "center",
  margin: "30px auto 44px",
  "@media": {
    [phone]: { width: 75, margin: "16px auto 25px" },
    [standardMotion]: {
      transition: `transform ${pressTransition}`,
    },
  },
});
export const card = style({
  position: "absolute",
  width: "100%",
  height: "100%",
  backgroundSize: "cover",
  backgroundPosition: "center",
  border: "4px solid #10141a",
  borderRadius: "7% / 5%",
  boxShadow:
    "0 0 0 1px #ceae7777, 0 10px 22px #0009, inset 0 0 0 1px #e3c78aaa",
  background:
    "radial-gradient(ellipse at 50% 28%, #262c3a 0%, #121620 70%, #090b10 100%)",
  overflow: "hidden",
  display: "grid",
  placeItems: "center",
  selectors: {
    '&[data-slot="left"]': {
      zIndex: 2,
      transform: "translate(-58%, 8%) rotate(-13deg)",
      filter: "brightness(0.9)",
    },
    '&[data-slot="center"]': {
      zIndex: 3,
      transform: "translate(0%, 0%) rotate(0deg)",
    },
    '&[data-slot="right"]': {
      zIndex: 2,
      transform: "translate(58%, 8%) rotate(13deg)",
      filter: "brightness(0.9)",
    },
    '&[data-muted="true"]': {
      filter: "brightness(0.74) saturate(0.84)",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `transform ${fanTransition}, box-shadow ${fanTransition}, filter ${fanTransition}`,
    },
  },
});
globalStyle(`${card}::before`, {
  content: '""',
  position: "absolute",
  inset: "3%",
  border: "1px solid #fce9c488",
  borderRadius: "5%",
  background:
    "linear-gradient(180deg,#08091011 30%,transparent 45%,#0b0c14e8 100%)",
  boxShadow: "0 0 0 10px #090b124f",
});
export const seal = style({
  position: "relative",
  width: "29%",
  top: "24%",
  aspectRatio: "1",
  display: "grid",
  placeItems: "center",
  background: "#0c1017dc",
  border: "1px solid #f2d295",
  borderRadius: "50%",
  boxShadow: "0 0 0 3px #0d1015aa,0 0 0 4px #f6da9977,0 4px 14px #0009",
});
globalStyle(`${seal} img`, {
  width: "56%",
  height: "auto",
  maxHeight: "66%",
  filter: "brightness(0) invert(.89) sepia(.45)",
});
globalStyle(`${seal} > span`, { width: "100%", height: "100%" });
export const caption = style({
  width: "90%",
  textAlign: "center",
  paddingBottom: 20,
});
export const editName = style({
  display: "flex",
  alignItems: "center",
  borderBottom: "1px solid transparent",
  borderImage: dividerTokens.cutAccentX + " 1",
  color: t.ink.gold,
  ":focus-within": { borderImage: "none", borderColor: t.ink.gold },
});
globalStyle(`${editName} input`, {
  font: `500 clamp(20px,2vw,26px)/1.25 ${t.font.display}`,
  background: "none",
  border: 0,
  outline: "none",
  minWidth: 0,
  flex: 1,
  color: t.ink.primary,
  textAlign: "center",
  padding: "5px 0 8px 14px",
});
globalStyle(`${editName} input::placeholder`, { color: t.ink.secondary });
export const count = style({
  marginTop: 10,
  color: t.ink.gold,
  font: `500 14px ${t.font.face}`,
});
globalStyle(`${count} span`, { padding: "0 6px" });
export const list = style({
  height: "clamp(252px,36vh,370px)",
  overflowY: "auto",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.color.edge} transparent`,
  "@media": { [phone]: { height: 228 } },
});
export const item = style({
  display: "flex",
  alignItems: "center",
  gap: 14,
  width: "100%",
  padding: "13px 12px",
  minHeight: 50,
  border: 0,
  borderBottom: "1px solid transparent",
  borderImage: dividerTokens.cutX + " 1",
  color: t.ink.primary,
  font: `500 16px ${t.font.display}`,
  textAlign: "left",
  cursor: "pointer",
  background: "none",
  ":hover": { background: t.color.surface },
  ":focus-visible": {
    outline: `2px solid ${t.color.focus}`,
    outlineOffset: -2,
  },
  selectors: {
    "&[aria-pressed=true]": {
      color: t.ink.gold,
      boxShadow: "inset 2px 0 #d7b77c",
      background: "linear-gradient(90deg,#ceab6c20,transparent)",
    },
  },
});
export const rarity = style([
  item,
  {
    width: "auto",
    flex: 1,
    justifyContent: "center",
    textTransform: "capitalize",
    border: rule,
    borderImage: "none",
    borderRadius: 6,
    fontSize: 14,
    minHeight: 40,
    padding: "6px 9px",
  },
]);
export const grow = style({ flex: 1, minWidth: 0, overflowWrap: "anywhere" });
export const overview = style({
  display: "grid",
  alignContent: "center",
  minWidth: 0,
  gap: 18,
});
export const detailName = style({
  display: "block",
  font: `500 clamp(20px,2vw,26px)/1.25 ${t.font.display}`,
  overflowWrap: "anywhere",
  color: t.ink.primary,
});
export const label = style({ color: t.ink.secondary });
export const details = style({
  display: "grid",
  alignContent: "start",
  font: `400 17px/1.4 ${t.font.face}`,
  color: t.ink.primary,
});
export const expand = style({ cursor: "pointer", color: t.ink.gold });
export const longList = style({
  maxHeight: 144,
  overflowY: "auto",
  lineHeight: 1.6,
  marginTop: 6,
  scrollbarWidth: "thin",
});
export const fact = style({
  display: "grid",
  gridTemplateColumns: "minmax(90px,32%) minmax(0,1fr)",
  gap: 8,
  borderTop: "1px solid transparent",
  borderImage: dividerTokens.cutX + " 1",
  paddingBlock: 13,
  ":first-child": { borderTop: 0 },
  overflowWrap: "anywhere",
});
export const footer = style([
  row,
  { width: "100%", justifyContent: "space-between" },
]);
globalStyle(`${split} ${stack}`, { alignContent: "start" });

export const settings = style([
  stack,
  {
    minHeight: "calc(clamp(252px,36vh,370px) + 130px)",
    alignContent: "start",
    "@media": { [phone]: { minHeight: 350 } },
  },
]);
export const exceptions = style({ maxHeight: 265, overflowY: "auto" });
export const crop = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  zIndex: -1,
});
globalStyle(`img.${sky}`, {
  width: "100%",
  height: "100%",
  objectFit: "cover",
});

export const tileButton = style({
  width: "100%",
  cursor: "pointer",
  border: 0,
  padding: 0,
  background: "transparent",
  color: t.ink.primary,
  borderRadius: 12,
  ":focus-visible": { outline: "2px solid " + t.color.focus },
});
export const tileArt = style({
  position: "relative",
  isolation: "isolate",
  display: "grid",
  placeItems: "center",
  width: "100%",
  paddingBlock: 12,
});
globalStyle(`${tileArt}::before`, {
  content: '""',
  position: "absolute",
  inset: "4% 6% 2%",
  borderRadius: "50%",
  background:
    "radial-gradient(ellipse at 50% 58%, rgba(226, 194, 134, 0.30) 0%, rgba(215, 183, 124, 0.08) 46%, transparent 72%)",
  opacity: 0.22,
  pointerEvents: "none",
  zIndex: 0,
  "@media": {
    [standardMotion]: {
      transition: `opacity ${fanTransition}, transform ${fanTransition}`,
    },
  },
});
globalStyle(`${tileArt} ${fan}`, {
  width: "40%",
  maxWidth: 132,
  zIndex: 1,
});
globalStyle(`${tileButton}:is(:hover,:focus-visible) ${tileArt}::before`, {
  opacity: 0.92,
  transform: "scale(1.06)",
});
globalStyle(
  `${tileButton}:is(:hover,:focus-visible) ${card}[data-slot="left"]`,
  {
    transform: "translate(-74%, 5%) rotate(-18deg)",
    boxShadow:
      "0 0 0 1px #e0c18899, 0 14px 26px #000b, inset 0 0 0 1px #ebd39ccc",
    filter: "brightness(1)",
  },
);
globalStyle(
  `${tileButton}:is(:hover,:focus-visible) ${card}[data-slot="center"]`,
  {
    transform: "translate(0%, -10%) scale(1.045)",
    boxShadow:
      "0 0 0 1px #f0d295cc, 0 18px 34px #000c, inset 0 0 0 1px #f8e2b2dd",
  },
);
globalStyle(
  `${tileButton}:is(:hover,:focus-visible) ${card}[data-slot="right"]`,
  {
    transform: "translate(74%, 5%) rotate(18deg)",
    boxShadow:
      "0 0 0 1px #e0c18899, 0 14px 26px #000b, inset 0 0 0 1px #ebd39ccc",
    filter: "brightness(1)",
  },
);
globalStyle(
  `${tileButton}:is(:hover,:focus-visible) ${card}[data-muted="true"]`,
  {
    filter: "brightness(0.9) saturate(0.94)",
  },
);
globalStyle(`${tileButton}:active ${fan}`, {
  transform: "scale(0.985)",
});
const narrowHeader = "(max-width: 600px)";
export const formatCode = style({
  width: "256px",
  "@media": { [narrowHeader]: { order: 2, width: "100%" } },
});
globalStyle(`${dialog} > header:has(${formatCode})`, {
  alignItems: "center",
  "@media": {
    [narrowHeader]: { flexWrap: "wrap", justifyContent: "space-between" },
  },
});
globalStyle(`${dialog} > header > div:has(> ${formatCode})`, {
  "@media": { [narrowHeader]: { display: "contents" } },
});
globalStyle(`${dialog} > header, ${dialog} > footer`, {
  borderImage: dividerTokens.cutX + " 1",
});

globalStyle('section[aria-label="Formats"] article h2', {
  whiteSpace: "normal",
  overflowWrap: "anywhere",
  lineHeight: 1.18,
});
globalStyle(
  'section[aria-label="Formats"] article:has(' +
    tileButton +
    ") > div:last-child",
  { paddingInline: 6, gap: 8, alignItems: "center" },
);
globalStyle(
  'section[aria-label="Formats"] article:has(' +
    tileButton +
    ") > div:last-child p",
  { fontSize: t.type.sm },
);

globalStyle(
  ':root[data-device="phone"] section[aria-label="Formats"] article:has(' +
    tileButton +
    ") > div:last-child",
  {
    flexDirection: "column",
    alignItems: "center",
    textAlign: "center",
    gap: 12,
  },
);
globalStyle(
  ':root[data-device="phone"] section[aria-label="Formats"] article h2',
  { fontSize: t.type.lg },
);
globalStyle(
  ':root[data-device="phone"] section[aria-label="Formats"] article:has(' +
    tileButton +
    ") > div:last-child button",
  {
    width: "auto",
    height: "max(44px, 40PX)",
    paddingInline: 18,
    fontSize: t.type.sm,
    gap: 6,
    borderRadius: 24,
  },
);

export const linkedIcon = style({
  display: "inline-flex",
  verticalAlign: "middle",
  marginInlineStart: "0.35em",
  fontSize: "0.75em",
  color: t.ink.muted,
});

export const portraitLinks = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: t.space.xs,
  marginTop: t.space.md,
});

export const portraitLink = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: `5px ${t.space.sm}`,
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  textDecoration: "none",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: `color ${pressTransition}, border-color ${pressTransition}, background-color ${pressTransition}`,
    },
  },
  ":hover": {
    color: t.ink.goldBright,
    borderColor: t.ink.gold,
    background: t.glass.elevated,
  },
  ":focus-visible": {
    outline: `2px solid ${t.color.focus}`,
    outlineOffset: "2px",
  },
});

export const disclosure = style({
  display: "grid",
  minWidth: 0,
});

export const disclosureTrigger = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.xs,
  width: "fit-content",
  padding: `3px ${t.space.sm}`,
  marginLeft: `calc(-1 * ${t.space.sm})`,
  border: "1px solid transparent",
  borderRadius: t.radius.sm,
  background: "transparent",
  color: t.ink.goldBright,
  font: `500 ${t.type.sm}/1.35 ${t.font.face}`,
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: `background-color ${pressTransition}, border-color ${pressTransition}, color ${pressTransition}`,
    },
  },
  ":hover": {
    background: t.glass.control,
    borderColor: t.glass.border,
  },
  ":focus-visible": {
    outline: `2px solid ${t.color.focus}`,
    outlineOffset: "2px",
  },
});

globalStyle(`${disclosureTrigger} > span`, {
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.xs,
});

export const disclosureChevron = style({
  color: t.ink.muted,
  flexShrink: 0,
  "@media": {
    [standardMotion]: {
      transition: `transform ${fanTransition}, color ${pressTransition}`,
    },
  },
  selectors: {
    '&[data-open="true"]': {
      transform: "rotate(180deg)",
      color: t.ink.goldBright,
    },
  },
});

export const disclosureBody = style({
  overflow: "hidden",
});

export const historyPill = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "1px 6px",
  borderRadius: t.radius.pill,
  background: t.status.warningFill,
  color: t.ink.goldBright,
  fontFamily: t.font.mono,
  fontSize: t.type.xs,
  fontWeight: 600,
});

export const historyList = style({
  display: "grid",
  gap: t.space.xs,
  marginTop: t.space.sm,
  paddingTop: t.space.xs,
  maxHeight: "196px",
  overflowY: "auto",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.color.edge} transparent`,
});

export const historyEntry = style({
  display: "grid",
  gap: "3px",
  padding: `${t.space.xs} ${t.space.sm}`,
  borderRadius: t.radius.sm,
  background: t.glass.control,
  border: `1px solid ${t.glass.border}`,
});

export const historyHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: t.space.xs,
  fontSize: t.type.xs,
  color: t.ink.muted,
});

export const historyVersion = style({
  fontFamily: t.font.mono,
  fontWeight: 600,
  color: t.ink.goldBright,
});

export const historyNote = style({
  fontSize: t.type.xs,
  color: t.ink.secondary,
  lineHeight: 1.4,
});

export const detailsSplitDialog = style({
  selectors: {
    ':root[data-shell="wide"] &': {
      width: "min(860px, 92vw)",
    },
    ':root[data-shell="compact"] &[data-presentation="drawer"]': {
      width: "100%",
      marginInline: "auto",
    },
  },
});

export const stageShowcase = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  gap: t.space.sm,
});

globalStyle(`${stageShowcase} ${fan}`, {
  width: "44%",
  maxWidth: 132,
  margin: "12px auto 26px",
});

export const stageCaption = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  textAlign: "center",
  width: "100%",
  gap: "2px",
});

export const stagePane = style({
  display: "flex",
  flexDirection: "column",
  height: "100%",
  minHeight: 0,
});

export const stageHeader = style({
  display: "flex",
  flexDirection: "column",
  gap: t.space.sm,
  paddingRight: "36px",
  paddingBottom: t.space.md,
  borderBottom: "1px solid transparent",
  borderImage: dividerTokens.cutX + " 1",
});

export const stageTitle = style({
  margin: 0,
  fontFamily: t.font.display,
  fontSize: t.type.xl,
  fontWeight: 500,
  color: t.ink.primary,
  lineHeight: 1.2,
});

export const stageBody = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  paddingBlock: t.space.sm,
  scrollbarWidth: "thin",
  scrollbarColor: `${t.color.edge} transparent`,
});

export const stageFooter = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  paddingTop: t.space.md,
  borderTop: "1px solid transparent",
  borderImage: dividerTokens.cutX + " 1",
});
