import { createVar, globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import { shellTokens } from "../../components/shell/shell.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

/**
 * Collection Packs, as approved (CP-01 to CP-13): the owned pack library and
 * the borderless opening stage. Lengths are in the pixel scale of the
 * approved references.
 */
const phone = ':root[data-device="phone"] &';
const phoneLandscape =
  ':root[data-device="phone"][data-orientation="landscape"] &';
const arrive = cssEase(m.ease.arrive);
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "3px",
} as const;
const TOOLBAR_STACKED = "packs (inline-size < 40rem)";

/** A wrapper's colours, set per pack. */
export const hue = createVar();
export const deep = createVar();
export const glow = createVar();

export const page = style({
  containerName: "packs",
  containerType: "inline-size",
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "row",
  alignItems: "stretch",
  overflow: "hidden",
});
export const main = style({
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 0`,
  selectors: { [phone]: { padding: "22px 22px 0" } },
});
export const toolbar = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "12px 16px",
});
globalStyle(`${toolbar} > *`, { minWidth: 0 });
export const search = style({
  flex: "1 1 280px",
  minWidth: "220px",
  maxWidth: "440px",
  "@container": {
    [TOOLBAR_STACKED]: {
      flex: "1 1 100%",
      maxWidth: "none",
    },
  },
});
globalStyle(`${search} > div > div`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: "12px",
  backgroundColor: "rgba(14, 15, 20, 0.74)",
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  borderColor: "rgba(255, 255, 255, 0.11)",
  boxShadow: "none",
});
globalStyle(`${search} input`, {
  height: "100%",
  border: 0,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: "16px",
  boxShadow: "none",
});
export const filterControls = style({
  marginLeft: "auto",
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "10px",
  "@container": {
    [TOOLBAR_STACKED]: {
      marginLeft: 0,
      width: "100%",
    },
  },
});
export const filterSelect = style({
  width: t.size.toolbarSelectMd,
  flexShrink: 0,
  "@container": {
    [TOOLBAR_STACKED]: {
      flex: "1 1 160px",
      width: "auto",
      minWidth: "160px",
    },
  },
});

export const scroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  marginInline: "-20px",
  paddingInline: "20px",
  WebkitMaskImage:
    "linear-gradient(180deg,transparent 0,#000 30px,#000 calc(100% - 28px),transparent 100%)",
  maskImage:
    "linear-gradient(180deg,transparent 0,#000 30px,#000 calc(100% - 28px),transparent 100%)",
  selectors: {
    [phone]: {
      marginInline: "-22px",
      paddingInline: "22px",
      scrollPaddingBottom: "140px",
    },
  },
});
export const grid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, 280px)",
  justifyContent: "start",
  gap: "36px 30px",
  padding: "44px 0 56px",
  margin: 0,
  listStyle: "none",
  selectors: {
    [phone]: {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      gap: "32px 18px",
      padding: "28px 0 150px",
    },
    [phoneLandscape]: {
      gridTemplateColumns: "repeat(auto-fill, minmax(170px, 1fr))",
      padding: "22px 0 40px",
    },
  },
});
export const tile = style({
  display: "flex",
  flexDirection: "column",
});
export const tileFooterRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  width: "100%",
  minWidth: 0,
});
/** Top-right sparkle notification dot for newly acquired sealed products in the grid. */
export const newPackDot = style({
  top: "10px",
  right: "10px",
  zIndex: 4,
});
export const inspectorTitleRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  minWidth: 0,
});
export const packQtyBadge = style({
  flexShrink: 0,
  minWidth: "46px",
  padding: "5px 11px 6px",
  borderRadius: "10px",
  border: "1px solid rgba(215, 183, 124, 0.36)",
  background: "rgba(65, 48, 29, 0.38)",
  color: "#f0dfc0",
  font: `21px/1 ${shellTokens.serif}`,
  textAlign: "center",
  whiteSpace: "nowrap",
});
export const wrapperSlot = style({
  position: "relative",
  width: "212px",
  height: "240px",
  maxWidth: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  transform:
    "perspective(780px) rotateX(var(--sw-tilt-x, 0deg)) rotateY(var(--sw-tilt-y, 0deg)) scale(var(--sw-tilt-scale, 1))",
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [phone]: { height: "200px" },
    "&:hover": { willChange: "transform" },
  },
});
export const setName = style({
  margin: "14px 0 0",
  font: `22px/1.2 ${shellTokens.serif}`,
  fontWeight: 500,
  color: shellTokens.ink,
  selectors: { [phone]: { fontSize: "19px", marginTop: "12px" } },
});
export const inspectorTitle = style({
  position: "relative",
  zIndex: 1,
  margin: "8px 0 0",
  font: `500 28px/1.18 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
export const inspectorAction = style({
  position: "relative",
  zIndex: 1,
  marginTop: "22px",
  width: "100%",
});
globalStyle(`${inspectorAction} > button`, { width: "100%" });
export const owned = style({
  margin: "6px 0 0",
  font: `24px/1.2 ${shellTokens.serif}`,
  color: "#e8dcc6",
});
/** A pack on the shelf: the 3D still, or the drawn wrapper until it is ready. */
export const packArt = style({
  position: "relative",
  display: "block",
  width: "100%",
  aspectRatio: "238 / 420",
});
const stillArrive = keyframes({ from: { opacity: 0 }, to: { opacity: 1 } });
export const still = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  filter: "drop-shadow(0 18px 20px #000b)",
  "@media": {
    [standardMotion]: {
      animation: `${stillArrive} ${m.duration.scene}s ${arrive} both`,
    },
  },
});
/** Light crossing the foil on hover or focus, inside the pinked crimps. */
/** A sealed pack, drawn in code: a foil wrapper with crimped ends, the set symbol and the label. */
export const wrapper = style({
  position: "relative",
  display: "block",
  width: "100%",
  aspectRatio: "238 / 420",
  borderRadius: "6px",
  overflow: "hidden",
  isolation: "isolate",
  containerType: "inline-size",
  background: [
    `radial-gradient(70% 34% at 50% 38%, ${glow}, transparent 70%)`,
    `radial-gradient(120% 60% at 20% 100%, ${deep}, transparent 70%)`,
    `linear-gradient(172deg, ${hue}, ${deep} 72%)`,
  ].join(","),
  boxShadow:
    "0 18px 34px #000c, inset 0 0 0 1px #ffffff26, inset 0 0 22px #00000080",
  selectors: {
    // Crimped seals at both ends.
    "&::before, &::after": {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      height: "5.4%",
      background: `repeating-linear-gradient(90deg, #ffffff40 0 2px, #00000050 2px 5px), linear-gradient(180deg, ${hue}, ${deep})`,
      zIndex: 2,
    },
    "&::before": { top: 0 },
    "&::after": { bottom: 0 },
  },
});
/** Light running across the foil. It moves only where motion is welcome. */
const sheenSweep = keyframes({
  "0%": { transform: "translateX(-120%) skewX(-16deg)" },
  "100%": { transform: "translateX(220%) skewX(-16deg)" },
});
export const sheen = style({
  position: "absolute",
  inset: 0,
  zIndex: 1,
  background:
    "linear-gradient(100deg, transparent 30%, #ffffff2e 46%, #ffffff0d 54%, transparent 66%)",
  mixBlendMode: "screen",
  pointerEvents: "none",
  transform: "translateX(-120%) skewX(-16deg)",
  "@media": {
    [standardMotion]: {
      selectors: {
        [`${wrapper}:hover &, ${tile}:focus-within &`]: {
          animation: `${sheenSweep} 1.6s ${arrive} 1`,
        },
      },
    },
  },
});
export const emblem = style({
  position: "absolute",
  left: "50%",
  top: "39.5%",
  width: "120%",
  aspectRatio: "1",
  transform: "translate(-50%, -50%)",
  borderRadius: "50%",
  // A sunburst of soft rays around the set symbol, as on the 3D print.
  background: [
    `radial-gradient(circle at 46% 44%, #ffffff40, ${glow} 22%, transparent 34%)`,
    `repeating-conic-gradient(from -90deg, #ffffff14 0 9deg, transparent 15deg 30deg)`,
  ].join(","),
  WebkitMaskImage: "radial-gradient(closest-side, #000 18%, transparent)",
  maskImage: "radial-gradient(closest-side, #000 18%, transparent)",
});
/** The set's official symbol, inked in gold through its own shape. */
export const symbol = style({
  position: "absolute",
  left: "50%",
  top: "39.5%",
  zIndex: 2,
  width: "44%",
  aspectRatio: "1",
  transform: "translate(-50%, -50%)",
  background: "linear-gradient(180deg, #fbecc4, #f2dba6 55%, #c39a52)",
  maskSize: "contain",
  WebkitMaskSize: "contain",
  maskRepeat: "no-repeat",
  WebkitMaskRepeat: "no-repeat",
  maskPosition: "center",
  WebkitMaskPosition: "center",
});
export const label = style({
  position: "absolute",
  left: "6%",
  right: "6%",
  bottom: "12%",
  zIndex: 2,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "10px",
  color: "#fbf3e4",
  textAlign: "center",
  textShadow: "0 2px 6px #000c",
});
/** The set's name, sized to the wrapper so a long word shrinks instead of breaking. */
/** A pack still loading: the wrapper's shape, dark and plain. */
export const blank = style({
  display: "block",
  width: "100%",
  aspectRatio: "238 / 420",
  borderRadius: "6px",
  background:
    "linear-gradient(170deg,#262c33,#151a20 70%), repeating-linear-gradient(90deg,#ffffff10 0 2px,transparent 2px 5px)",
  boxShadow: "0 18px 34px #000a, inset 0 0 0 1px #ffffff14",
});

export const center = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateRows: "2fr auto 3fr",
  justifyItems: "center",
  selectors: {
    "&::before": { content: '""' },
    "&::after": { content: '""' },
  },
});
export const quietTitle = style({
  margin: 0,
  font: `italic 34px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  textAlign: "center",
});
/** The opening stage: borderless over the whole window, the library inert below. */
export const stage = style({
  position: "fixed",
  inset: 0,
  width: "100%",
  height: "100%",
  maxWidth: "none",
  maxHeight: "none",
  margin: 0,
  padding: 0,
  border: 0,
  background: "transparent",
  color: shellTokens.ink,
  overflow: "hidden",
  selectors: {
    "&::backdrop": {
      background:
        "radial-gradient(80% 60% at 50% 40%, #0d1a2bcc, #04070bf2 75%)",
      backdropFilter: "blur(10px)",
    },
  },
});
/** The 3D stage, under the title, status and cards. */
export const stageCanvas = style({
  position: "absolute",
  inset: 0,
  zIndex: 0,
  pointerEvents: "none",
  overflow: "hidden",
});
export const stageInner = style({
  position: "relative",
  zIndex: 1,
  height: "100%",
  display: "flex",
  flexDirection: "column",
  padding: "26px 30px 0",
  selectors: { [phone]: { padding: "12px 12px 0" } },
});
/** Title centred, Close at the end, both outside the scrolling cards. */
export const stageHead = style({
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "1fr auto 1fr",
  alignItems: "start",
  gap: "12px",
  paddingTop: "30px",
  paddingBottom: "20px",
  selectors: { [phone]: { paddingTop: "6px", paddingBottom: "12px" } },
});
export const stageClose = style({
  justifySelf: "end",
  marginTop: "-30px",
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "54px",
  height: "54px",
  border: 0,
  borderRadius: "12px",
  background: "#ffffff14",
  color: shellTokens.ink,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { background: "#ffffff24" },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.35, cursor: "default" },
    [phone]: { marginTop: 0 },
  },
  "@media": { [touch]: { minWidth: TOUCH_TARGET, minHeight: TOUCH_TARGET } },
});
globalStyle(`${stageClose} svg`, { width: "30px", height: "30px" });
export const stageTitle = style({
  gridColumn: 2,
  margin: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "11px",
  font: `28px/1.18 ${shellTokens.serif}`,
  fontWeight: 400,
  textAlign: "center",
  textShadow: "0 2px 10px #000",
  selectors: { [phone]: { fontSize: "21px", gap: "8px", paddingTop: "4px" } },
});
export const stageTitleSymbol = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  filter: "drop-shadow(0 2px 6px rgba(0, 0, 0, 0.7))",
});
globalStyle(`${stageTitleSymbol} img`, {
  width: "26px",
  height: "26px",
  maxWidth: "26px",
  maxHeight: "26px",
});
globalStyle(`${stageTitleSymbol} img`, {
  "@media": {
    "(max-width: 767px)": {
      width: "20px",
      height: "20px",
      maxWidth: "20px",
      maxHeight: "20px",
    },
  },
});
export const stageBody = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  overflowY: "auto",
  padding: "16px 4% 40px",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  WebkitMaskImage:
    "linear-gradient(180deg, transparent 0, #000 24px, #000 calc(100% - 24px), transparent 100%)",
  maskImage:
    "linear-gradient(180deg, transparent 0, #000 24px, #000 calc(100% - 24px), transparent 100%)",
  selectors: { [phone]: { padding: "12px 4px 28px" } },
});
export const status = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "22px",
  marginTop: "34px",
  font: `29px/1.2 ${shellTokens.serif}`,
  textAlign: "center",
});
/** With the pack staged, it waits in this space and the status sits below it. */
export const packArea = style({
  flex: 1,
  minHeight: "240px",
  margin: "12px 0 28px",
  alignSelf: "stretch",
});
export const statusStaged = style([
  status,
  {
    flexShrink: 0,
    marginTop: "8px",
    paddingBottom: "36px",
    font: `25px/1.2 ${shellTokens.serif}`,
    selectors: { [phone]: { fontSize: "21px", paddingBottom: "20px" } },
  },
]);
const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  width: "48px",
  height: "48px",
  borderRadius: "50%",
  border: "3px solid #ffffff2b",
  borderTopColor: "#efe2c9",
  "@media": { [standardMotion]: { animation: `${spin} 1s linear infinite` } },
});

export const cards = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: "22px 16px",
  width: "100%",
  maxWidth: "calc(5 * 184px + 4 * 16px)",
  margin: "auto",
  padding: "16px 0",
  listStyle: "none",
  perspective: "1400px",
  selectors: {
    [phone]: {
      maxWidth: "100%",
      gap: "14px 10px",
      margin: "20px auto auto",
    },
    [phoneLandscape]: {
      maxWidth: "100%",
    },
  },
});
globalStyle(`${cards} > li`, {
  flex: "0 0 min(184px, calc((100% - 64px) / 5))",
  minWidth: 0,
  "@media": {
    "(max-aspect-ratio: 1/1)": {
      flex: "0 0 calc((100% - 48px) / 4)",
    },
  },
});
globalStyle(`:root[data-device="phone"] ${cards} > li`, {
  flex: "0 0 calc((100% - 20px) / 3)",
});
/** Laid out but unseen while the 3D cards are dealt onto it. */
export const cardsDealing = style([cards, { opacity: 0 }]);
/** Interactive tilt wrapper around each card slot so revealed cards react in 3D on hover. */
export const slotTilt = style({
  position: "relative",
  width: "100%",
  transformStyle: "preserve-3d",
  transition: "transform 180ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    "&:hover": {
      zIndex: 4,
      willChange: "transform",
    },
  },
});
/** One card slot: a button that turns the card over or zooms it forward once revealed. */
export const slot = style({
  appearance: "none",
  position: "relative",
  display: "block",
  width: "100%",
  aspectRatio: "63 / 88",
  padding: 0,
  border: 0,
  borderRadius: "5%/3.6%",
  background: "none",
  cursor: "pointer",
  transformStyle: "preserve-3d",
  selectors: {
    "&:focus-visible": focus,
  },
});
export const side = style({
  position: "absolute",
  inset: 0,
  borderRadius: "inherit",
  overflow: "hidden",
  backfaceVisibility: "hidden",
  WebkitBackfaceVisibility: "hidden",
  boxShadow: "0 12px 26px #000b",
});
export const front = style([side, { transform: "rotateY(180deg)" }]);
export const backImage = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
});
/** A foil card catches the light once it is face up. */
export const foil = style({
  position: "absolute",
  inset: 0,
  borderRadius: "inherit",
  background:
    "linear-gradient(115deg, #ff7ad933 10%, #7af3ff33 30%, #fff38a33 50%, #9b7aff33 70%, #7affb633 90%)",
  mixBlendMode: "color-dodge",
  pointerEvents: "none",
});
export const actions = style({
  flexShrink: 0,
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  alignItems: "center",
  minHeight: "84px",
  marginTop: "0",
  padding: "12px 0 28px",
  selectors: { [phone]: { padding: "8px 0 16px" } },
});
export const actionsGroup = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  alignItems: "center",
  gap: "24px",
  selectors: { [phone]: { gap: "14px" } },
});
export const actionsDealing = style([actions, { opacity: 0 }]);
globalStyle(`${actionsGroup} > button`, { minWidth: "234px" });
globalStyle(`${actionsGroup} > button`, {
  "@media": { [touch]: { minWidth: "150px" } },
});
/** Named for assistive technology only: the section's heading, where focus lands when the last pack goes. */
export const srOnly = style({
  position: "absolute",
  width: "1px",
  height: "1px",
  overflow: "hidden",
  clip: "rect(0 0 0 0)",
  whiteSpace: "nowrap",
});
export const openAnotherBtn = style({});
export const openAnotherArrow = style({
  position: "relative",
  top: "-0.5px",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  lineHeight: 0,
  flexShrink: 0,
  transition: "transform 180ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${openAnotherBtn}:hover:not(:disabled) &`]: {
      transform: "translateX(3px)",
    },
  },
});

/** Centered 3D opening stage for non-booster-pack sealed containers & boxes. */
export const sealedStageHost = style({
  position: "absolute",
  inset: 0,
  zIndex: 2,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  pointerEvents: "none",
  transition: "opacity 240ms ease, transform 240ms ease",
  opacity: 1,
  transform: "scale(1)",
});
export const sealedStageExiting = style([
  sealedStageHost,
  {
    opacity: 0,
    transform: "translateY(3%) scale(.91)",
  },
]);
export const sealedStageModel = style({
  width: "min(640px, 84vw)",
  height: "min(640px, 70vh)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});

/** Bare borderless 3D sealed product slot in the opening result grid (no card chrome, badge, or label). */
export const sealedGrantSlot = style({
  appearance: "none",
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  aspectRatio: "63 / 88",
  padding: 0,
  border: 0,
  borderRadius: t.radius.md,
  background: "none",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": focus,
  },
});
export const sealedGrantStill = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  height: "100%",
  filter: "drop-shadow(0 16px 22px rgba(0, 0, 0, 0.72))",
});
export const sealedZoomSubject = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  pointerEvents: "auto",
  cursor: "grab",
  filter: "drop-shadow(0 28px 46px rgba(0, 0, 0, 0.78))",
});
export const sealedZoomStill = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  pointerEvents: "none",
});
