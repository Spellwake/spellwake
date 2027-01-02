import { CARD_CURSOR_SELECTORS } from "../cards/card-cursor-selectors";
import { grip } from "../cards/card-interaction.css";
import { createVar, globalStyle, style } from "@vanilla-extract/css";
import { dividerTokens } from "@spellwake/ui/dividers";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { glassEdge, navigationGlass } from "../../components/shell/glass.css";

/**
 * The live Three.js 3D match table (NP-01 to NP-03) and its overlays.
 * All felt, cards, sleeves, instanced deck stacks, shadows, and status rims
 * render on the WebGL2 canvas; transparent hit/anchor boxes align interactive
 * controls and SVG overlays to the projected 3D cards.
 */
const ivory = t.ink.ivory;
const gold = t.ink.goldBright;
const combatTeal = "#5ec7c4";

export const stage = style({
  position: "absolute",
  inset: 0,
  // The cards' own stacking stays inside the table: everything drawn over
  // the table (the result band, chat, pills) stays above every card.
  isolation: "isolate",
  // Clipped, not hidden: focusing a held card must never scroll the table.
  overflow: "clip",
  background: "#0c0d11",
  userSelect: "none",
});
export const canvas = style({
  position: "absolute",
  inset: 0,
  display: "block",
  width: "100%",
  height: "100%",
  touchAction: "none",
});
export const hitLayer = style({
  position: "absolute",
  inset: 0,
  pointerEvents: "none",
});
export const hitAnchor = style({
  position: "absolute",
  pointerEvents: "auto",
});
export const hitButton = style({
  containerType: "size",
  touchAction: "none",
  appearance: "none",
  display: "block",
  position: "relative",
  width: "100%",
  height: "100%",
  padding: 0,
  border: 0,
  borderRadius: "6PX",
  background: "transparent",
  color: "inherit",
  font: "inherit",
  selectors: {
    [`&:not(${grip}):not([data-card-cursor])`]: { cursor: "pointer" },
    ...CARD_CURSOR_SELECTORS,
    "&:focus-visible": {
      outline: `3PX solid ${t.color.focus}`,
      outlineOffset: "3PX",
    },
    "&:disabled": { cursor: "default" },
  },
});

// Everything printed over a card. MatchTable cuts a raised hand card out of it,
// so the badges pass behind that card while the button keeps its whole hit area.
export const raisedMask = style({
  position: "absolute",
  inset: 0,
  pointerEvents: "none",
  clipPath: "var(--raised-clip, none)",
});

globalStyle(`${stage}[data-holding], ${stage}[data-holding] *`, { cursor: "grabbing !important" });

export const attackOffer = style({
  position: "absolute",
  pointerEvents: "none",
  left: "18%",
  width: "64%",
  height: "clamp(6px, 14cqw, 15px)",
  bottom: "calc(100% + 3px)",
  background: combatTeal,
  clipPath: "polygon(0 85%, 50% 0, 100% 85%, 100% 100%, 50% 43%, 0 100%)",
  selectors: { '&[data-selected="true"]': { background: gold } },
});
export const foldedAnchor = style({
  position: "absolute",
  inset: 0,
  pointerEvents: "none",
});
export const landCount = style({
  ...navigationGlass,
  position: "absolute",
  top: "-6PX",
  left: "-4PX",
  padding: "3PX 5PX",
  minWidth: "26PX",
  minHeight: "23PX",
  borderRadius: "6PX",
  border: `1PX solid ${glassEdge}`,
  color: ivory,
  font: `600 13PX/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  cursor: "pointer",
  pointerEvents: "auto",
  selectors: {
    "&[data-far]": { top: "auto", bottom: "-6PX", left: "auto", right: "-4PX" },
    "&:hover": { borderColor: gold },
    "&:disabled": { pointerEvents: "none" },
    "&:focus-visible": { outline: `2PX solid ${t.color.focus}` },
  },
  "@media": {
    "(max-width: 600px)": {
      fontSize: "11PX",
      padding: "2PX 3PX",
      minWidth: "23PX",
      minHeight: "21PX",
      top: "-18PX",
      selectors: { "&[data-far]": { bottom: "-18PX" } },
    },
  },
});
export const planarDieBadge = style({
  ...navigationGlass,
  position: "absolute",
  left: "50%",
  bottom: "-10PX",
  transform: "translateX(-50%)",
  display: "inline-flex",
  alignItems: "center",
  gap: "4PX",
  padding: "2PX 7PX",
  borderRadius: t.radius.pill,
  border: `1PX solid ${glassEdge}`,
  color: ivory,
  font: `600 11PX/1.1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  pointerEvents: "none",
  selectors: {
    '&[data-ready="true"]': {
      borderColor: gold,
      color: gold,
    },
  },
});

export const planarDieHint = style({
  position: "absolute",
  left: "50%",
  bottom: "calc(100% + 10PX)",
  transform: "translateX(-50%)",
  width: "max-content",
  maxWidth: "236PX",
  padding: "7PX 11PX",
  borderRadius: t.radius.md,
  border: `1PX solid ${glassEdge}`,
  background: t.glass.elevated,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
  font: `500 ${t.type.sm}/1.35 ${t.font.face}`,
  pointerEvents: "none",
  opacity: 0,
  transition: "opacity 120ms ease",
  selectors: {
    [`${hitButton}:hover &, ${hitButton}:focus-visible &`]: { opacity: 1 },
  },
});

// One struck material for every live number on a card: an enamel plate in a
// brass rim, with a dark keyline to part it from any illustration. The loyalty
// and defense stamps draw the same recipe as shaped vectors.
const keyline = "#07080c";
const plateLit = createVar();
const plateShade = createVar();
const struckPlate = {
  vars: { [plateLit]: "#343b50", [plateShade]: "#0b0d14" },
  border: "max(1PX, 0.085em) solid transparent",
  background: [
    "linear-gradient(90deg, rgba(255, 244, 220, 0.045) 50%, transparent 0) padding-box",
    `linear-gradient(${plateLit}, ${plateShade} 78%) padding-box`,
    `linear-gradient(160deg, #fbf0d6, ${t.ink.gold} 38%, #8f6c3b 72%, #d3ae71) border-box`,
  ].join(", "),
  /* token-allow: contact shadow and keyline scale with the badge on its card */
  boxShadow: `0 0 0 max(0.75PX, 0.05em) ${keyline}, 0 0.1em 0.28em rgba(0, 0, 0, 0.62)`,
} as const;

export const badge = style({
  position: "absolute",
  right: "-4PX",
  bottom: "-4PX",
  minWidth: "24PX",
  padding: "3PX 6PX",
  borderRadius: "999PX",
  border: `1.5PX solid ${gold}`,
  ...navigationGlass,
  color: ivory,
  font: `600 12PX/1 ${t.font.face}`,
  textAlign: "center",
  pointerEvents: "none",
  whiteSpace: "nowrap",
});
// Projected card text is sized to each hit target, including during camera motion.
const cardInk = style({
  position: "absolute",
  color: t.color.ink,
  fontFamily: t.font.face,
  fontWeight: 700,
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1,
  whiteSpace: "nowrap",
  pointerEvents: "none",
  WebkitTextStroke: `0.16em ${t.ink.inverse}`,
  paintOrder: "stroke fill",
  textShadow: `0 1PX 2PX ${t.ink.inverse}`,
});
export const powerToughness = style([cardInk, {
  right: "5%",
  bottom: "2%",
  display: "grid",
  justifyItems: "end",
  gap: "0.16em",
  fontSize: "min(24cqi, 28cqb, clamp(11PX, 14.5cqi, 18PX))",
  selectors: {
    [`${hitAnchor}[data-pt-projected="true"] &`]: {
      left: "var(--pt-x)",
      top: "var(--pt-y)",
      right: "auto",
      bottom: "auto",
      transformOrigin: "100% 100%",
      transform: "translate(-100%, -100%) rotate(var(--pt-rot, 0deg))",
      fontSize: "min(24cqi, 24cqb, clamp(11PX, min(14.5cqi, 14.5cqb), 18PX))",
    },
  },
}]);
globalStyle(`${powerToughness} [data-card-icon]`, {
  display: "block",
  fontSize: "min(20cqmin, clamp(10PX, 12cqmin, 16PX))",
});
// Cover the printed stamp instead of sitting beside it. The projected point is
// the corner of the P/T box, or the middle of a battle's Defense stamp.
globalStyle(`${hitAnchor}[data-pt-projected="true"] ${powerToughness} [data-card-icon="loyalty"]`, {
  transform: "translate(min(50% - 6.4cqmin, 5cqmin), min(50% - 7.4cqmin, 3cqmin))",
});
globalStyle(`${hitAnchor}[data-pt-projected="true"][data-landscape-face] ${powerToughness} [data-card-icon="defense"]`, {
  transform: "translate(38%, 38%)",
});
export const statPair = style({ whiteSpace: "nowrap" });
/** Corners stay tighter than a counter's, like the printed P/T box it covers. */
export const statBadge = style({
  ...struckPlate,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  boxSizing: "border-box",
  minWidth: "2.35em",
  height: "1.44em",
  paddingInline: "0.34em",
  borderRadius: "0.36em",
  color: t.ink.primary,
  fontFamily: t.font.face,
  fontWeight: 800,
  fontVariantNumeric: "lining-nums",
  lineHeight: 1,
  letterSpacing: 0,
  WebkitTextStroke: "0",
  textShadow: `0 0.06em 0.08em ${keyline}`,
  selectors: {
    // The projected point is the printed box's own corner. Overlap it slightly.
    [`${hitAnchor}[data-pt-projected="true"] ${powerToughness} &`]: {
      transform: "translate(2.4cqmin, 1.6cqmin)",
    },
  },
});
// Center the visible numerals rather than reserving descender space.
globalStyle(`${statBadge} > ${statPair}`, { textBoxTrim: "trim-both", textBoxEdge: "cap alphabetic" });
globalStyle(`${statPair} [data-tone="buffed"]`, {
  color: t.status.liveInk,
});
globalStyle(`${statPair} [data-tone="reduced"]`, {
  color: `color-mix(in srgb, ${t.status.dangerInk} 67%, red)`,
});
// The slash sits low against full-height numerals, like the signs below.
export const statSlash = style({
  position: "relative",
  top: "-0.08em",
  marginInline: "0.06em",
  opacity: 0.72,
});
export const copyCount = style([cardInk, {
  top: "4%",
  left: "5%",
  fontSize: "clamp(10PX, 13cqi, 15PX)",
}]);

export const seatCrestDivider = style({
  width: "100%",
  minWidth: "34PX",
  height: "1PX",
  marginBlock: "1PX",
  background: dividerTokens.cutAccentX,
});

// Match the life readout below the portrait. The card and the seal use
// the same surface, type and contrast preferences at different scales.
const readout = {
  ...navigationGlass,
  boxShadow: t.shadow.card,
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  color: t.ink.ivory,
  fontFamily: t.font.face,
  fontWeight: 600,
  lineHeight: 1.1,
  fontVariantNumeric: "tabular-nums",
} as const;

// At extreme zoom-out even the summary would cover the stats.
const miniature = "(inline-size < 19PX) or (block-size < 27PX)";
export const designations = style({
  ...struckPlate,
  position: "absolute",
  borderRadius: t.radius.pill,
  lineHeight: 1.1,
  fontFamily: t.font.face,
  fontWeight: 700,
  left: "2%",
  bottom: "23%",
  display: "inline-flex",
  alignItems: "center",
  gap: "0.2em",
  padding: "0.16em 0.3em",
  color: gold,
  pointerEvents: "none",
  fontSize: "min(17cqi, 18cqb, 16PX)",
  "@container": { [miniature]: { display: "none" } },
});
export const counterRow = style({
  position: "absolute",
  left: "50%",
  top: "30%",
  transform: "translate(-50%, -50%)",
  width: "96%",
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  gap: "0.18em",
  pointerEvents: "none",
  fontSize: "clamp(8PX, min(15cqi, 16cqb), 16PX)",
  selectors: {
    "&[data-stacked]": { top: "37%" },
  },
  "@container": {
    [miniature]: {
      pointerEvents: "auto",
      width: "min(5PX, 45cqi)",
      aspectRatio: "1",
      borderRadius: t.radius.pill,
      background: t.ink.ivory,
      boxShadow: `0 0 0 1PX ${t.ink.inverse}`,
    },
  },
});
// Very distant cards cannot fit two rows above the stats. Keep one
// summary and leave the complete list available in card inspection.
const distant = "(inline-size < 27PX) or (block-size < 39PX)";
export const counterSummary = style({
  display: "none",
  "@container": {
    [distant]: { display: "flex", justifyContent: "center" },
    [miniature]: { display: "none" },
  },
});
export const counterLine = style({
  "@container": {
    [distant]: { selectors: { [`${counterRow}[data-multiple] &`]: { display: "none" } } },
    [miniature]: { display: "none" },
  },
  display: "flex",
  justifyContent: "center",
  gap: "0.18em",
  minWidth: 0,
});
export const counterMark = style({
  pointerEvents: "auto",
  ...struckPlate,
  color: t.ink.primary,
  fontFamily: t.font.face,
  fontWeight: 800,
  fontVariantNumeric: "lining-nums",
  lineHeight: 1.1,
  borderRadius: t.radius.pill,
  display: "inline-flex",
  boxSizing: "border-box",
  alignItems: "center",
  justifyContent: "center",
  minWidth: 0,
  height: "clamp(1.42em, 1.26em + 5cqi, 1.58em)",
  gap: "clamp(0.1em, 4cqi - 0.4PX, 0.23em)",
  paddingInline: "clamp(0.15em, 9cqi - 1.4PX, 0.42em)",
  whiteSpace: "nowrap",
  textShadow: `0 0.06em 0.08em ${keyline}`,
  // The rim stays brass. The enamel and its numeral carry the direction.
  selectors: {
    '&[data-tone="buffed"]': {
      vars: { [plateLit]: "#1f4a3c", [plateShade]: "#07140f" },
      color: t.status.liveInk,
    },
    '&[data-tone="reduced"]': {
      vars: { [plateLit]: "#54262a", [plateShade]: "#14090b" },
      color: t.status.dangerInk,
    },
  },
});
export const counterIcon = style({
  width: "1em",
  height: "1em",
  flexShrink: 1,
  minWidth: 0,
});
export const counterCount = style({
  flexShrink: 0,
  // Center the visible numerals rather than reserving descender space.
  textBoxTrim: "trim-both",
  textBoxEdge: "cap alphabetic",
});
/** Measured from the font: signs center 0.25em up, numerals 0.3725em. */
export const counterSign = style({
  position: "relative",
  top: "-0.1225em",
});
export const counterDelta = style([counterCount, {
  fontSize: "min(1em, 14cqi)",
}]);
export const counterName = style({
  fontSize: "0.85em",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: { "&::first-letter": { textTransform: "uppercase" } },
});
/**
 * Lightweight interactive overlay aligned directly over each seat's native 3D
 * Portrait Seal in the WebGL scene: zero 2D image duplication, compact
 * life badge cleanly below the seal rim, crisp name, and icon-only counter badges.
 */
export const seatCrest = style({
  appearance: "none",
  position: "absolute",
  left: 0,
  top: 0,
  // Projection writes the transform and size directly on the WebGL frame. The
  // life total measures itself from that size, so it zooms with the seal.
  willChange: "transform",
  containerType: "size",
  display: "inline-flex",
  flexDirection: "column",
  alignItems: "center",
  padding: 0,
  margin: 0,
  border: 0,
  background: "transparent",
  color: ivory,
  whiteSpace: "nowrap",
  pointerEvents: "none",
  zIndex: 600,
  userSelect: "none",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "4px",
      borderRadius: "50%",
    },
  },
});

export const seatCrestHitbox = style({
  display: "block",
  width: "100%",
  height: "100%",
  borderRadius: "50%",
  pointerEvents: "auto",
  cursor: "pointer",
  selectors: {
    [`${seatCrest}[data-inert="true"] &`]: {
      cursor: "default",
    },
  },
});

// At phone sizes the player strip already shows the name, life and counters.
// Keep the tabletop seal usable without laying a duplicate label over the deck.
const collapseSeatDetails = {
  "(max-width: 540px), (max-height: 480px)": { display: "none" },
} as const;

export const seatCrestLifeBadge = style({
  "@media": collapseSeatDetails,
  position: "absolute",
  left: "50%",
  // Held by its lower edge, just inside the seal's outer rim. At any zoom it
  // grows over the seal, never out onto the cards beside it.
  bottom: "-9%",
  transform: "translateX(-50%)",
  zIndex: 2,
  ...readout,
  minWidth: "52%",
  padding: "0.12em 0.5em",
  textAlign: "center",
  // The WebGL hitbox uses CSS pixels, independent of the shell's display density.
  fontSize: `clamp(10PX, 25cqi, calc(${t.type.lg} / var(--sw-display-scale)))`,
  selectors: {
    [`${seatCrest}[data-targetable="true"] &`]: { borderColor: t.ink.gold },
    [`${seatCrest}[data-targeted="true"] &`]: { borderColor: t.ink.goldBright },
  },
});

// Grow outwards after three rows so a full pool stays clear of the hand.
const crestResources = style({
  "@media": collapseSeatDetails,
  position: "absolute",
  top: "50%",
  transform: "translateY(-50%)",
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
  gap: "3PX",
  pointerEvents: "none",
  selectors: {
    "&:has(> :nth-child(4))": {
      display: "grid",
      gridAutoFlow: "column",
      gridTemplateRows: "repeat(3, auto)",
      justifyItems: "start",
    },
  },
});

export const seatCrestMana = style([
  crestResources,
  { right: "calc(100% + 3PX)", direction: "rtl" },
]);
export const seatCrestCounters = style({
  "@media": collapseSeatDetails,
  position: "absolute",
  top: "50%",
  left: "calc(100% + 3PX)",
  transform: "translateY(-50%)",
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
  gap: "4PX",
  pointerEvents: "none",
});

export const seatSealFuseLayer = style({
  position: "absolute",
  inset: 0,
  zIndex: 1,
  pointerEvents: "none",
});

export const seatSealFuseSvg = style({
  position: "absolute",
  left: "-24%",
  top: "-24%",
  width: "148%",
  height: "148%",
  transform: "scaleY(0.955)",
  transformOrigin: "50% 52%",
  overflow: "visible",
  pointerEvents: "none",
});
export const seatCrestResourceGroup = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
  gap: "3PX",
});
export const seatCrestCounterGrid = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
  gap: "3PX",
  selectors: {
    "&:has(> :nth-child(4))": {
      display: "grid",
      gridAutoFlow: "column",
      gridTemplateRows: "repeat(3, auto)",
      justifyItems: "start",
    },
  },
});

export const seatCrestChip = style({
  display: "inline-flex",
  direction: "ltr",
  alignItems: "center",
  gap: "3PX",
  padding: "2PX 5PX",
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
  font: `700 calc(${t.type.xs} / var(--sw-display-scale))/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  selectors: {
    '&[data-tone="poison"]': {
      borderColor: t.status.successBorder,
      color: "#4ade80" /* token-allow: MTG semantic poison counter green */,
    },
    '&[data-tone="energy"]': {
      borderColor: t.status.infoBorder,
      color: "#38bdf8" /* token-allow: MTG semantic energy counter cyan */,
    },
    '&[data-tone="experience"]': {
      borderColor: "rgba(192, 132, 252, 0.45)" /* token-allow: MTG semantic experience counter violet border */,
      color: "#c084fc" /* token-allow: MTG semantic experience counter violet */,
    },
    '&[data-tone="rad"]': {
      borderColor: t.status.liveBorder,
      color: "#a3e635" /* token-allow: MTG semantic rad counter lime */,
    },
    '&[data-tone="commander"]': {
      borderColor: t.ink.gold,
      color: t.ink.goldBright,
    },
    '&[data-tone="commander-danger"]': {
      borderColor: t.status.dangerBorder,
      color: t.status.dangerInk,
    },
    '&[data-tone="neutral"]': {
      borderColor: t.ink.gold,
      color: t.ink.gold,
    },
  },
});

export const seatCrestCount = style({
  color: ivory,
  fontWeight: 700,
});
export const srOnly = style({
  position: "absolute",
  width: "1PX",
  height: "1PX",
  overflow: "hidden",
  clip: "rect(0 0 0 0)",
  whiteSpace: "nowrap",
});

/** Declaration lines, over the table and under the floating controls. */
export const lines = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  overflow: "visible",
  pointerEvents: "none",
});
export const line = style({
  fill: "none",
  strokeWidth: "2.4PX",
  strokeLinecap: "round",
  filter: `drop-shadow(0 0 4PX ${t.status.dangerInk})`,
  selectors: {
    '&[data-tone="copper"]': { stroke: t.status.dangerInk },
  },
});
export const lineHead = style({
  selectors: {
    '&[data-tone="copper"]': { fill: t.status.dangerInk },
  },
});

/** Damage controls, beside the cards and portraits they assign to (DA-01 to DA-08). */
export const pillLayer = style({
  position: "absolute",
  inset: 0,
  zIndex: 12,
  pointerEvents: "none",
});
export const pill = style({
  position: "absolute",
  transform: "translate(-50%, -50%)",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "3PX",
  pointerEvents: "auto",
  selectors: {
    '&[data-seat-fallback="true"]': {
      padding: "5PX 8PX 6PX",
      borderRadius: t.radius.lg,
      border: `1PX solid ${glassEdge}`,
      ...navigationGlass,
      boxShadow: t.shadow.card,
    },
  },
});
export const pillLabel = style({
  font: `600 ${t.type.xs}/1.15 ${t.font.face}`,
  color: t.ink.ivory,
  maxWidth: "148PX",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const damageList = style({
  position: "absolute",
  overflowY: "auto",
  overscrollBehavior: "contain",
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  padding: t.space.sm,
  gap: t.space.sm,
  borderRadius: t.radius.xl,
  background: t.glass.elevated,
  backdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
  color: t.ink.primary,
  fontFamily: t.font.face,
  overflowWrap: "anywhere",
  boxSizing: "border-box",
  pointerEvents: "auto",
});
globalStyle(`${damageList} > div`, {
  minHeight: "54PX",
  padding: t.space.xs,
  fontSize: t.type.md,
});

/** Lightweight accessible hit & caption host aligned over the 3D Foreground stack. */
export const pileHost = style({
  position: "absolute",
  zIndex: 4,
  left: 0,
  top: 0,
  transformOrigin: "0 0",
  userSelect: "none",
});

/**
 * The spell being cast on its own face, beside the table, and the lines from
 * its sentences to what was chosen for them (MM-06, MT-02). Nothing here is
 * pressed: the cards, portraits and pile take every choice.
 */
export const sourceLayer = style({
  position: "absolute",
  inset: 0,
  zIndex: 4,
  pointerEvents: "none",
  userSelect: "none",
});
export const railChoices = style({
  position: "absolute",
  transform: "translate(-100%, -100%)",
  width: "340PX",
  overflowY: "auto",
  overscrollBehavior: "contain",
  pointerEvents: "auto",
  padding: t.space.xs,
  boxSizing: "border-box",
  scrollbarWidth: "thin",
});
/** Zero-face caption/tag anchor positioned cleanly over the 3D Foreground Casting card. */
export const physicalCastHost = style({
  position: "absolute",
  left: 0,
  top: 0,
  pointerEvents: "none",
});

export const targetArrows = style({
  position: "absolute",
  pointerEvents: "none",
});
