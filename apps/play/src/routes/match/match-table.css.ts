import { globalStyle, style } from "@vanilla-extract/css";
import { dividerTokens } from "@spellwake/ui/dividers";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { glassEdge, navigationGlass } from "../../components/shell/glass.css";
import { shellTokens } from "../../components/shell/shell.css";

/**
 * The live Three.js 3D match table (NP-01 to NP-03) and its overlays.
 * All felt, cards, sleeves, instanced deck stacks, shadows, and status rims
 * render on the WebGL2 canvas; transparent hit/anchor boxes align interactive
 * controls and SVG overlays to the projected 3D cards.
 */
const ivory = t.ink.ivory;
const gold = t.ink.goldBright;
const combatTeal = "#5ec7c4";
const teal = "#7fe9e0";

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
  cursor: "pointer",
  selectors: {
    "&:focus-visible": {
      outline: `3PX solid ${t.color.focus}`,
      outlineOffset: "3PX",
    },
    "&:disabled": { cursor: "default" },
  },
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
// The lower edge of the resting command fan extends below the viewport.
export const roleBadge = style([badge, {
  top: "48%",
  left: "50%",
  bottom: "auto",
  right: "auto",
  transform: "translate(-50%, -50%)",
}]);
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
  gap: "0.1em",
  fontSize: "min(30cqi, 35cqb, clamp(11PX, 17cqi, 20PX))",
}]);
export const statPair = style({ whiteSpace: "nowrap" });
globalStyle(`${statPair} [data-tone="buffed"]`, {
  color: t.status.liveInk,
});
globalStyle(`${statPair} [data-tone="reduced"]`, {
  color: `color-mix(in srgb, ${t.status.dangerInk} 67%, red)`,
});
export const statSlash = style({
  marginInline: "0.035em",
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
export const counterRow = style({
  position: "absolute",
  left: "50%",
  top: "30%",
  transform: "translate(-50%, -50%)",
  width: "96%",
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  gap: "0.11em",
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
  gap: "0.11em",
  minWidth: 0,
});
export const counterMark = style({
  pointerEvents: "auto",
  ...readout,
  display: "inline-flex",
  boxSizing: "border-box",
  alignItems: "center",
  justifyContent: "center",
  minWidth: 0,
  height: "clamp(1.42em, 1.26em + 5cqi, 1.58em)",
  gap: "clamp(0.1em, 4cqi - 0.4PX, 0.23em)",
  paddingInline: "clamp(0.15em, 9cqi - 1.4PX, 0.42em)",
  whiteSpace: "nowrap",
  textShadow: `0 1PX 2PX ${t.ink.inverse}`,
  selectors: {
    '&[data-tone="buffed"]': { color: t.status.liveInk },
    '&[data-tone="reduced"]': { color: t.status.dangerInk },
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
export const counterDelta = style([counterCount, {
  fontSize: "min(1em, 14cqi)",
  fontVariantNumeric: "tabular-nums",
}]);
export const counterName = style({
  fontSize: "0.85em",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: { "&::first-letter": { textTransform: "uppercase" } },
});
export const seatLabel = style({
  position: "absolute",
  transform: "translate(-50%, -50%)",
  font: `20PX/1.2 ${shellTokens.serif}`,
  letterSpacing: "0.02em",
  color: ivory,
  textShadow: "0 1PX 6PX #000a",
  pointerEvents: "none",
  whiteSpace: "nowrap",
});
/**
 * Lightweight interactive overlay aligned directly over each seat's native 3D
 * Portrait Seal in the WebGL scene: zero 2D image duplication, compact
 * life badge cleanly below the seal rim, crisp name, and icon-only counter badges.
 */
export const hoverFace = style({
  position: "absolute", zIndex: 620, pointerEvents: "none",
  borderRadius: "5% / 3.6%", boxShadow: t.shadow.modal,
  "@media": { "(hover: none)": { display: "none" } },
});

export const carryLayer = style({
  position: "absolute", inset: 0, zIndex: 750, cursor: "grabbing", touchAction: "none",
});

export const seatCrest = style({
  appearance: "none",
  position: "absolute",
  left: 0,
  top: 0,
  // Projection writes the transform directly on the WebGL frame.
  willChange: "transform",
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
  transition: "box-shadow 160ms ease",
  selectors: {
    [`${seatCrest}[data-inert="true"] &`]: {
      cursor: "default",
      pointerEvents: "none",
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
  top: "92%",
  transform: "translate(-50%, -50%)",
  ...readout,
  minWidth: "56%",
  // The WebGL hitbox uses CSS pixels, independent of the shell's display density.
  padding: "2PX 8PX",
  textAlign: "center",
  fontSize: `calc(${t.type.lg} / var(--sw-display-scale))`,
  selectors: {
    [`${seatCrest}[data-size="compact"] &`]: {
      fontSize: `calc(${t.type.sm} / var(--sw-display-scale))`,
      padding: "1PX 5PX",
    },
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
      color: t.status.successInk,
    },
    '&[data-tone="energy"]': {
      borderColor: t.status.warningBorder,
      color: t.status.warningInk,
    },
    '&[data-tone="experience"]': {
      borderColor: t.status.infoBorder,
      color: t.status.infoInk,
    },
    '&[data-tone="rad"]': {
      borderColor: t.status.liveBorder,
      color: t.status.liveInk,
    },
    '&[data-tone="commander"]': {
      borderColor: t.ink.gold,
      color: t.ink.goldBright,
    },
    '&[data-tone="commander-danger"]': {
      borderColor: t.status.dangerBorder,
      color: t.status.dangerInk,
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
/** A player offered as a defender, or chosen as one. */
export const seatAnchor = style({
  position: "relative",
  display: "inline-flex",
  borderRadius: "999PX",
  selectors: {
    '&[data-recipient="offered"]': {
      boxShadow: `0 0 0 2PX ${combatTeal}cc`,
    },
    '&[data-recipient="assigned"]': {
      boxShadow: `0 0 0 2.5PX ${combatTeal}, 0 0 16PX ${combatTeal}99`,
    },
    // A player who is out of the game stays in their seat, muted.
    "&[data-out]": { opacity: 0.54 },
    '&[data-recipient="marked"]': {
      boxShadow: `0 0 0 2PX ${gold}, 0 0 14PX color-mix(in srgb, ${gold} 53%, transparent)`,
    },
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
  background: t.glass.elevated,
  borderRadius: t.radius.sm,
  boxShadow: t.shadow.card,
  pointerEvents: "auto",
});
globalStyle(`${pill} button`, { width: "44PX", height: "44PX" });
globalStyle(`${pill} span`, { width: "52PX", height: "44PX" });

export const damageList = style({
  position: "absolute",
  left: "50%",
  top: "50%",
  transform: "translate(-50%, -50%)",
  width: "min(92vw, 480PX)",
  maxHeight: "40dvh",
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
  selectors: {
    "&[data-spell]": { top: "59%", maxHeight: "32dvh" },
    ':root[data-shell="compact"][data-orientation="portrait"] &[data-spell]': {
      top: "68%",
      maxHeight: "29dvh",
    },
  },
  "@media": {
    "(max-height: 480px)": { top: "57%", maxHeight: "44dvh", width: "min(60vw, 420PX)" },
  },
});
globalStyle(`${damageList}[data-spell] > div`, {
  "@media": {
    "(max-width: 600px)": { minHeight: "54PX", paddingBlock: "4PX" },
  },
});

export const divisionReadout = style({
  selectors: {
    ':root[data-shell="compact"][data-orientation="portrait"] &&': {
      left: "5vw",
      transform: "none",
      maxWidth: "49vw",
    },
  },
});

/** The spell pile, to the right of the table and facing the camera (CP-01 to CP-10). */
export const pileHost = style({
  position: "absolute",
  left: 0,
  top: 0,
  transformOrigin: "0 0",
  userSelect: "none",
});
// Hide the floating corner controller-initial ("Y") medallion over stack cards.
globalStyle(`${pileHost} [role="option"] > span`, { display: "none" });

/**
 * While a spell waits for its target, a player is chosen by their portrait:
 * this button covers the picture, and the rest of the chip still moves the
 * camera.
 */
export const seatTarget = style({
  appearance: "none",
  position: "absolute",
  inset: "-2PX",
  padding: 0,
  border: 0,
  borderRadius: "999PX",
  background: `${teal}20`,
  boxShadow: `inset 0 0 0 2PX ${teal}, 0 0 12PX ${teal}66`,
  cursor: "pointer",
  selectors: {
    "&:hover": { background: `${teal}3d` },
    "&:focus-visible": {
      outline: `3PX solid ${ivory}`,
      outlineOffset: "2PX",
    },
  },
});

/** What a cast waits for, named over the table (BC-02, BC-04). */
export const castPrompt = style({
  position: "absolute",
  left: 0,
  right: 0,
  top: "24%",
  display: "flex",
  justifyContent: "center",
  pointerEvents: "none",
  color: ivory,
  font: `26PX/1.2 ${shellTokens.serif}`,
  letterSpacing: "0.02em",
  textShadow: "0 1PX 6PX #000c",
  whiteSpace: "nowrap",
  selectors: {
    // Upright on a phone the pending spell stands at the upper right, so the
    // prompt sits beneath it.
    ':root[data-shell="compact"][data-orientation="portrait"] &': {
      top: "46%",
      fontSize: "22PX",
    },
    // A divided amount's pills stand above the cards there, so its words
    // sit higher, between the spell and the pills.
    ':root[data-shell="compact"][data-orientation="portrait"] &[data-raised]': {
      top: "37%",
    },
  },
  "@media": {
    // On a phone held sideways the pills leave no clear place over the
    // table: the words stand with the actions instead.
    "(max-height: 480px)": {
      selectors: { "&[data-raised]": { display: "none" } },
    },
  },
});
globalStyle(`${castPrompt} p`, { margin: 0 });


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
export const sourceFace = style({
  position: "absolute",
  left: 0,
  top: 0,
  filter: "drop-shadow(0 6PX 14PX #000a)",
});

export const pendingCastFallback = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  padding: "12px",
  height: "100%",
  boxSizing: "border-box",
  color: ivory,
  font: `500 ${t.type.sm}/1.25 ${shellTokens.serif}`,
  background: t.glass.elevated,
});

export const targetArrows = style({
  position: "absolute",
  pointerEvents: "none",
});
