import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

/**
 * The live Three.js 3D match table (NP-01 to NP-03) and its overlays.
 * All felt, cards, sleeves, instanced deck stacks, shadows, and status rims
 * render on the WebGL2 canvas; transparent hit/anchor boxes align interactive
 * controls and SVG overlays to the projected 3D cards.
 */
const ivory = "#f4ead2";
const gold = "#e7cf9f";
// Unified luminous Spellwake teal-blue across both spell targeting and combat arrows.
const combatTeal = "#5ec7c4";
const blockTeal = "#9cd8d4";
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
export const loadingVeil = style({
  position: "absolute",
  inset: 0,
  zIndex: 20,
  display: "grid",
  placeItems: "center",
  background:
    "radial-gradient(circle at 50% 45%, #151821 0%, #0c0d11 72%, #08090c 100%)",
  opacity: 1,
  transition: "opacity 240ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    '&[data-ready="true"]': {
      opacity: 0,
      pointerEvents: "none",
    },
  },
});
export const loadingVeilLabel = style({
  color: ivory,
  font: `500 15px/1.3 ${shellTokens.serif}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  opacity: 0.76,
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

export const badge = style({
  position: "absolute",
  right: "-4PX",
  bottom: "-4PX",
  minWidth: "24PX",
  padding: "3PX 6PX",
  borderRadius: "999PX",
  border: `1.5PX solid ${gold}`,
  background: "#0c1016f2",
  color: ivory,
  font: `600 12PX/1 ${shellTokens.serif}`,
  textAlign: "center",
  pointerEvents: "none",
  whiteSpace: "nowrap",
});
export const countBadge = style([
  badge,
  { right: "auto", left: "-4PX", bottom: "-4PX" },
]);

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
export const seatCrest = style({
  appearance: "none",
  position: "absolute",
  // Centers the circular hitbox dead-center over the native 3D seal's projected center
  transform: "translate(-50%, -50%)",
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
  borderRadius: "50%",
  pointerEvents: "auto",
  cursor: "pointer",
  transition: "box-shadow 160ms ease",
  selectors: {
    [`${seatCrest}[data-inert="true"] &`]: {
      cursor: "default",
      pointerEvents: "none",
    },
    [`${seatCrest}[data-targetable="true"]:hover &`]: {
      boxShadow: `0 0 0 2px ${blockTeal}, 0 0 18px rgba(127, 233, 224, 0.55)`,
    },
  },
});

/** Compact life badge anchored cleanly BELOW the 3D seal's bottom rim so it never covers the portrait. */
export const seatCrestLifeBadge = style({
  position: "absolute",
  left: "50%",
  top: "calc(100% + 2px)",
  transform: "translateX(-50%)",
  minWidth: "34px",
  padding: "2px 9px",
  borderRadius: "999px",
  background: "rgba(11, 14, 21, 0.9)",
  border: "1.5px solid rgba(215, 183, 124, 0.72)",
  boxShadow: "0 4px 12px rgba(0, 0, 0, 0.72)",
  color: "#fff5dc",
  font: `700 14px/1.15 ${shellTokens.serif}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "center",
  pointerEvents: "auto",
  cursor: "pointer",
  transition: "border-color 160ms ease, box-shadow 160ms ease",
  selectors: {
    [`${seatCrest}[data-inert="true"] &`]: {
      cursor: "default",
      pointerEvents: "none",
    },
    [`${seatCrest}[data-size="compact"] &`]: {
      minWidth: "28px",
      padding: "1px 7px",
      fontSize: "12px",
    },
    [`${seatCrest}[data-targetable="true"] &`]: {
      borderColor: combatTeal,
      boxShadow: `0 0 10px rgba(94, 199, 196, 0.65), 0 4px 12px rgba(0, 0, 0, 0.72)`,
    },
    [`${seatCrest}[data-targeted="true"] &`]: {
      borderColor: blockTeal,
      boxShadow: `0 0 14px rgba(127, 233, 224, 0.8), 0 4px 12px rgba(0, 0, 0, 0.72)`,
    },
  },
});

/** Clean, understated serif name sitting directly below the life badge (no heavy chrome). */
export const seatCrestName = style({
  position: "absolute",
  left: "50%",
  top: "calc(100% + 28px)",
  transform: "translateX(-50%)",
  color: ivory,
  font: `600 12.5px/1.1 ${shellTokens.serif}`,
  letterSpacing: "0.02em",
  textShadow: "0 1px 6px rgba(0, 0, 0, 0.96), 0 0 2px rgba(0, 0, 0, 0.9)",
  pointerEvents: "none",
  selectors: {
    [`${seatCrest}[data-size="compact"] &`]: {
      top: "calc(100% + 23px)",
      fontSize: "11px",
    },
  },
});

/** Compact icon-only counter badges flanking cleanly beside the 3D seal. */
export const seatCrestCounters = style({
  position: "absolute",
  left: "calc(100% + 6px)",
  top: "50%",
  transform: "translateY(-50%)",
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  pointerEvents: "none",
});

export const seatCrestCounterChip = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "3px",
  padding: "2px 6px",
  borderRadius: "999px",
  border: "1px solid rgba(215, 183, 124, 0.45)",
  background: "rgba(11, 14, 21, 0.9)",
  boxShadow: "0 3px 8px rgba(0, 0, 0, 0.65)",
  color: "#ece5d5",
  font: `700 11px/1 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
  pointerEvents: "auto",
  selectors: {
    '&[data-tone="poison"]': {
      borderColor: "rgba(128, 214, 134, 0.72)",
      color: "#9ef0a3",
    },
    '&[data-tone="energy"]': {
      borderColor: "rgba(235, 191, 98, 0.72)",
      color: "#fbd680",
    },
    '&[data-tone="experience"]': {
      borderColor: "rgba(147, 190, 240, 0.72)",
      color: "#a7d0ff",
    },
    '&[data-tone="rad"]': {
      borderColor: "rgba(176, 224, 92, 0.72)",
      color: "#cbf278",
    },
  },
});

export const seatCrestCounterCount = style({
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
  filter: "drop-shadow(0 0 6PX rgba(94, 199, 196, 0.55))",
  selectors: {
    '&[data-tone="copper"]': { stroke: combatTeal },
    '&[data-tone="ivory"]': { stroke: blockTeal },
  },
});
export const lineHead = style({
  selectors: {
    '&[data-tone="copper"]': { fill: combatTeal },
    '&[data-tone="ivory"]': { fill: blockTeal },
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
      boxShadow: `0 0 0 2PX ${gold}, 0 0 14PX ${gold}88`,
    },
  },
});

/** Damage controls, beside the cards and portraits they assign to (DA-01 to DA-08). */
const coarse = "(pointer: coarse)";
export const pillLayer = style({
  position: "absolute",
  inset: 0,
  zIndex: 12,
  pointerEvents: "none",
});
export const leader = style({
  fill: "none",
  stroke: `${gold}d9`,
  strokeWidth: "1.4PX",
  strokeLinecap: "round",
});
export const pill = style({
  position: "absolute",
  left: 0,
  top: 0,
  display: "grid",
  gridTemplateColumns: "var(--pill-step) minmax(0, 1fr) var(--pill-step)",
  alignItems: "center",
  width: "112PX",
  height: "36PX",
  boxSizing: "border-box",
  borderRadius: "7PX",
  border: `1PX solid ${gold}`,
  background: "rgba(12, 16, 23, 0.88)",
  backdropFilter: "blur(12px)",
  boxShadow: "0 8PX 20PX rgba(0, 0, 0, 0.56)",
  color: ivory,
  pointerEvents: "auto",
  vars: { "--pill-step": "36PX" },
  "@media": {
    [coarse]: {
      width: "136PX",
      // Its buttons are 44 high inside the border.
      height: "47PX",
      vars: { "--pill-step": "44PX" },
    },
  },
});
export const pillStep = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "100%",
  height: "100%",
  padding: 0,
  border: 0,
  borderRadius: "999PX",
  background: "none",
  color: "inherit",
  font: `400 22PX/1 ${shellTokens.serif}`,
  cursor: "pointer",
  selectors: {
    "&:disabled": { opacity: 0.34, cursor: "default" },
    "&:focus-visible": {
      outline: `2PX solid ${ivory}`,
      outlineOffset: "-4PX",
    },
    "&:not(:disabled):hover": { background: "#ffffff14" },
  },
});
export const pillAmount = style({
  display: "block",
  textAlign: "center",
  font: `400 24PX/1 ${shellTokens.serif}`,
  fontVariantNumeric: "tabular-nums",
});
/** The player's name above a pill that hangs from their portrait. */
export const pillCaption = style({
  position: "absolute",
  left: "50%",
  bottom: "calc(100% + 4PX)",
  transform: "translateX(-50%)",
  font: `14PX/1 ${shellTokens.serif}`,
  color: ivory,
  textShadow: "0 1PX 4PX #000c",
  whiteSpace: "nowrap",
  pointerEvents: "none",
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

/** Choosing a mode on the original card (MC-01, MC-02): over the dimmed table. */
export const modeDialog = style({
  width: "100vw",
  height: "100dvh",
  maxWidth: "none",
  maxHeight: "none",
  margin: 0,
  padding: 0,
  border: 0,
  background: "#0b100ccc",
  color: ivory,
  overflow: "hidden",
  userSelect: "none",
  selectors: { "&::backdrop": { background: "transparent" } },
});
export const modeScreen = style({
  height: "100%",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "24PX",
  padding: "24PX 20PX 28PX",
  "@media": {
    // A phone on its side: everything draws closer so Cancel stays in view.
    "(max-height: 480px)": { gap: "8PX", padding: "8PX 16PX 10PX" },
  },
});
export const modeHeading = style({
  margin: 0,
  font: `600 44PX/1.1 ${shellTokens.serif}`,
  letterSpacing: "0.01em",
  textShadow: "0 2PX 8PX #000c",
  "@media": {
    // Beside View Battlefield, and clear of it: the faces start beneath both.
    "(max-height: 480px)": { fontSize: "26PX", marginTop: "-40PX" },
  },
});
/**
 * The faces. Two rows on a small phone are taller than the screen, so they
 * scroll here while View Battlefield, Cancel and Next stay in view.
 */
export const modeFaces = style({
  flex: "0 1 auto",
  alignSelf: "stretch",
  minHeight: 0,
  display: "flex",
  justifyContent: "center",
  overflowY: "auto",
  overscrollBehavior: "contain",
  // Room for a face's shadow inside the scrolling edge.
  padding: "4PX 0 6PX",
  margin: "-4PX 0 -6PX",
});
// Keep unavailable modes dimmed/disabled without noisy "No legal targets" caption clutter.
globalStyle(`${modeFaces} span[id]`, { display: "none" });
export const modeFooter = style({
  display: "flex",
  justifyContent: "center",
  gap: "16PX",
  minWidth: "min(220PX, 70vw)",
});
globalStyle(`${modeFooter} > button`, { flex: 1 });
/** Next, once enough modes are marked: the one gold action (MM-03). */
export const modeNext = style({});
globalStyle(`${modeFooter} > button${modeNext}:enabled`, {
  borderColor: "#fff3c9",
  background: "linear-gradient(180deg, #f6e7b4, #d8c07a)",
  color: "#1d1a10",
  textShadow: "none",
});
globalStyle(`${modeFooter} > button${modeNext}:enabled:hover`, {
  background: "linear-gradient(180deg, #fdf1c6, #e3cc88)",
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
export const sourceFace = style({
  position: "absolute",
  left: 0,
  top: 0,
  filter: "drop-shadow(0 6PX 14PX #000a)",
});
export const sourceLines = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  overflow: "visible",
  fill: ivory,
  filter: "drop-shadow(0 1PX 2PX #000a)",
});
globalStyle(`${sourceLines} path`, {
  fill: "none",
  stroke: ivory,
  strokeWidth: 1.75,
  strokeLinecap: "round",
});
export const sourceLineEnd = style({
  fill: "#1a211b",
  stroke: ivory,
  strokeWidth: 2,
});

/**
 * Pending targeted spell hovering cleanly in front of your hand with a live
 * luminous teal-blue targeting arrow pointing directly to the cursor.
 */
export const pendingCastLayer = style({
  position: "absolute",
  inset: 0,
  zIndex: 5,
  pointerEvents: "none",
  overflow: "visible",
  userSelect: "none",
});

export const pendingCastCard = style({
  position: "absolute",
  left: 0,
  right: 0,
  marginInline: "auto",
  bottom: "clamp(140px, 20vh, 215px)",
  width: "clamp(165px, 20vh, 238px)",
  aspectRatio: "63 / 88",
  borderRadius: "11px",
  overflow: "hidden",
  border: `2px solid ${combatTeal}`,
  boxShadow: `0 18px 44px rgba(0, 0, 0, 0.68), 0 0 26px rgba(94, 199, 196, 0.42)`,
  background: "#12161d",
  selectors: {
    '&[data-placement="side"]': {
      left: "auto",
      right: "24px",
      marginInline: 0,
      bottom: "clamp(150px, 21vh, 225px)",
    },
  },
  "@media": {
    "(max-height: 700px)": {
      bottom: "132px",
      width: "152px",
      selectors: {
        '&[data-placement="side"]': {
          bottom: "144px",
        },
      },
    },
  },
});

export const pendingCastImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
});

export const pendingCastFallback = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  padding: "12px",
  height: "100%",
  boxSizing: "border-box",
  color: ivory,
  font: `500 14px/1.25 ${shellTokens.serif}`,
  background: "linear-gradient(160deg, #1b2230, #0d1118)",
});

export const pendingCastArrowSvg = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  overflow: "visible",
  pointerEvents: "none",
});

export const pendingCastArrowGlow = style({
  fill: "none",
  stroke: "rgba(94, 199, 196, 0.34)",
  strokeWidth: "8px",
  strokeLinecap: "round",
});

export const pendingCastArrowPath = style({
  fill: "none",
  stroke: combatTeal,
  strokeWidth: "3px",
  strokeLinecap: "round",
  filter: "drop-shadow(0 0 8px rgba(94, 199, 196, 0.65))",
});

export const pendingCastArrowHead = style({
  fill: combatTeal,
  filter: "drop-shadow(0 0 8px rgba(94, 199, 196, 0.72))",
});

export const pendingCastReticle = style({
  fill: "rgba(94, 199, 196, 0.14)",
  stroke: blockTeal,
  strokeWidth: "1.8px",
});
