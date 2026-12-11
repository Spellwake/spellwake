import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const boardRow = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: 10,
  minHeight: 72,
});

export const cardTile = style({
  position: "relative",
  width: 98,
  height: 136,
  borderRadius: 8,
  border: `1px solid ${t.color.edge}`,
  background: t.color.field,
  color: t.color.ink,
  padding: 6,
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  textAlign: "left",
  cursor: "pointer",
  overflow: "hidden",
  flexShrink: 0,
  "@media": {
    "(max-width: 960px)": {
      width: 76,
      height: 106,
    },
  },
  transition:
    "transform 160ms ease, border-color 160ms ease, box-shadow 160ms ease",
  selectors: {
    "&:hover": {
      borderColor: t.color.goldEdge,
      transform: "translateY(-3px)",
    },
    '&[data-tapped="true"]': {
      transform: "rotate(14deg)",
      opacity: 0.85,
    },
    '&[data-selected="true"]': {
      borderColor: t.color.focus,
      boxShadow: t.ring.glow,
    },
    '&[data-playable="true"]': {
      borderColor: t.color.goldEdge,
      boxShadow: `0 0 0 1px ${t.color.goldEdge}`,
    },
  },
});

export const cardTileArt = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  pointerEvents: "none",
});

export const cardTileScrim = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  height: "100%",
  pointerEvents: "none",
});

export const cardTitle = style({
  fontSize: 13,
  fontWeight: 600,
  lineHeight: 1.15,
  color: t.color.ink,
  textShadow: "0 1px 4px rgba(0, 0, 0, 0.9)",
  background: "rgba(10, 14, 20, 0.72)",
  padding: "2px 4px",
  borderRadius: 4,
});

export const cardMeta = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: 4,
  fontSize: 12,
  color: t.color.gold,
  background: "rgba(10, 14, 20, 0.82)",
  padding: "2px 5px",
  borderRadius: 4,
});

export const zoneCluster = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: 8,
  flexShrink: 0,
  width: "100%",
});

export const zonePill = style({
  padding: "5px 12px",
  borderRadius: 999,
  border: "1px solid rgba(215, 183, 124, 0.28)",
  background: "rgba(12, 16, 23, 0.84)",
  backdropFilter: "blur(12px)",
  boxShadow: "0 4px 14px rgba(0, 0, 0, 0.34)",
  color: "#eee7db",
  fontSize: 13,
  lineHeight: 1.2,
  cursor: "pointer",
  whiteSpace: "nowrap",
  selectors: {
    "&:hover": {
      borderColor: "#d7b77c",
      background: "rgba(22, 27, 36, 0.9)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const decisionCard = style({
  flex: 1,
  minWidth: 260,
  maxWidth: 680,
  padding: "12px 16px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.goldEdge}`,
  background: `color-mix(in srgb, ${t.color.menu} 94%, transparent)`,
  display: "flex",
  flexDirection: "column",
  gap: 10,
  // A long question scrolls inside its card, so the panel never outgrows
  // the screen or climbs over the players.
  maxHeight: "34vh",
  overflowY: "auto",
  overscrollBehavior: "contain",
  // A sideways phone has room for little more than the turn panel itself.
  "@media": { "(max-height: 480px)": { maxHeight: "22vh" } },
});

export const decisionTitle = style({
  margin: 0,
  fontSize: t.font.small,
  color: t.color.gold,
});

export const decisionRow = style({
  display: "flex",
  flexWrap: "wrap",
  gap: 8,
  alignItems: "center",
});

/** What a row of a built answer is about; it takes the room its buttons leave. */
export const decisionLabel = style({
  flex: "1 1 160px",
  minWidth: 0,
  fontSize: t.font.small,
  color: t.color.ink,
});
/** A row's own buttons stay together when the row wraps. */
export const decisionControls = style({
  display: "flex",
  flexWrap: "nowrap",
  alignItems: "center",
  gap: 8,
});
export const decisionAmount = style({
  minWidth: 56,
  textAlign: "center",
  fontSize: t.font.small,
  fontVariantNumeric: "tabular-nums",
  color: t.color.ink,
});
export const decisionList = style({
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: 8,
});

export const manaBar = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: 6,
  flexWrap: "wrap",
  fontSize: 13,
  fontVariantNumeric: "tabular-nums",
  color: "#eee7db",
  padding: "5px 14px",
  borderRadius: 999,
  background: "rgba(12, 16, 23, 0.84)",
  backdropFilter: "blur(12px)",
  border: "1px solid rgba(215, 183, 124, 0.34)",
  boxShadow: "0 4px 14px rgba(0, 0, 0, 0.36)",
});

export const inspectorBody = style({
  display: "grid",
  gridTemplateColumns: "minmax(180px, 240px) 1fr",
  gap: 16,
  alignItems: "start",
});

export const inspectorImg = style({
  width: "100%",
  borderRadius: 10,
  border: `1px solid ${t.color.edge}`,
});

export const inspectorText = style({
  display: "flex",
  flexDirection: "column",
  gap: 10,
  color: t.color.ink,
  fontSize: t.font.hint,
});

export const emptyShell = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: 24,
  selectors: {
    "&::before": {
      content: '""',
      flex: "2 1 0",
    },
    "&::after": {
      content: '""',
      flex: "3 1 0",
    },
  },
});

export const statusBadge = style({
  alignSelf: "center",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  padding: "5px 12px",
  borderRadius: 999,
  border: `1px solid ${t.color.edge}`,
  background: t.color.surface,
  color: t.color.muted,
  fontSize: 13,
  lineHeight: 1.2,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-heartbeat="warning"]': {
      borderColor: t.color.goldEdge,
      color: t.color.ink,
    },
  },
});
export const heartbeatDot = style({
  width: 7,
  height: 7,
  borderRadius: 999,
  background: t.color.muted,
  flexShrink: 0,
  selectors: {
    [`${statusBadge}[data-heartbeat="live"] &`]: {
      background: t.color.gold,
    },
    [`${statusBadge}[data-heartbeat="warning"] &`]: {
      background: t.color.focus,
    },
  },
});
/** The stack, an opening choice and a pending decision, under the actions. */
export const sideDecisions = style({
  display: "flex",
  flexDirection: "column",
  gap: 10,
  minWidth: 0,
});

/** Which source's damage is being assigned (DA-04 to DA-06): a chip each, with what it has assigned. */
export const damageSources = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "flex-end",
  gap: "8px",
  width: "100%",
});
export const damageChip = style({
  appearance: "none",
  flex: "1 1 0",
  minWidth: 0,
  display: "flex",
  alignItems: "center",
  gap: "8px",
  minHeight: "38px",
  padding: "5px 12px 5px 6px",
  borderRadius: "7px",
  border: "1px solid rgba(215, 183, 124, 0.28)",
  background: "rgba(12, 16, 23, 0.86)",
  backdropFilter: "blur(12px)",
  color: "#eee7db",
  font: "14px/1.15 inherit",
  fontFamily: "inherit",
  cursor: "pointer",
  selectors: {
    '&[aria-pressed="true"]': {
      background:
        "linear-gradient(180deg, rgba(215, 183, 124, 0.26), rgba(16, 20, 28, 0.92))",
      borderColor: "#e7cf9f",
      color: "#fff5dc",
      boxShadow: "0 0 12px rgba(231, 207, 159, 0.26)",
    },
    "&:focus-visible": {
      outline: `3px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});
export const damageName = style({
  flex: 1,
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  textAlign: "left",
});
export const damageCount = style({
  flexShrink: 0,
  fontVariantNumeric: "tabular-nums",
  color: "#e7cf9f",
});
/** A small window onto the card's picture. */
export const damageThumb = style({
  flexShrink: 0,
  width: "34px",
  height: "26px",
  borderRadius: "4px",
  backgroundColor: "#16181d",
  backgroundSize: "150% auto",
  backgroundPosition: "50% 21%",
  boxShadow: "0 0 0 1px rgba(215, 183, 124, 0.3)",
});
export const damageReadout = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  minHeight: "38px",
  padding: "4px 14px 4px 8px",
  borderRadius: "7px",
  border: "1px solid rgba(215, 183, 124, 0.32)",
  background: "rgba(12, 16, 23, 0.86)",
  backdropFilter: "blur(12px)",
  color: "#eee7db",
  fontSize: "15px",
  lineHeight: 1.15,
});

const portraitPhone =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const landscapePhone =
  ':root[data-shell="compact"][data-orientation="landscape"] &';
const coarse = "(pointer: coarse)";

/** Table chat (S4-02): non-pausing floating smoked-glass panel directly under top-left icons. */
export const chatPanel = style({
  position: "absolute",
  zIndex: 4,
  top: "68px",
  left: "16px",
  width: "344px",
  maxWidth: "calc(100% - 32px)",
  boxSizing: "border-box",
  padding: "12px 15px",
  borderRadius: "8px",
  border: "1px solid rgba(215, 183, 124, 0.32)",
  background: "rgba(12, 16, 23, 0.88)",
  backdropFilter: "blur(14px)",
  boxShadow: "0 14px 36px rgba(0, 0, 0, 0.52)",
  color: "#eee7db",
  fontSize: "15px",
  selectors: {
    // Upright, the players take the row under the corner controls.
    [portraitPhone]: {
      top: "148px",
      left: "16px",
      right: "16px",
      width: "auto",
    },
    [landscapePhone]: { top: "68px", left: "16px", width: "330px" },
  },
});
export const panelHeader = style({
  display: "flex",
  justifyContent: "space-between",
  alignItems: "center",
  paddingBottom: "8px",
  marginBottom: "8px",
  borderBottom: "1px solid rgba(215, 183, 124, 0.24)",
  font: '20px "Lora", Georgia, serif',
});
export const panelClose = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  border: 0,
  padding: "2px",
  background: "transparent",
  color: "#bdb5a7",
  cursor: "pointer",
  borderRadius: "6px",
  selectors: {
    "&:hover": { color: "#eee7db" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": { [coarse]: { minWidth: "44PX", minHeight: "44PX" } },
});
export const chatLog = style({
  height: "212px",
  maxHeight: "34vh",
  overflowY: "auto",
  overscrollBehavior: "contain",
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  padding: "2px 2px 10px",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    [landscapePhone]: { height: "96px" },
  },
});
// Read-only, the panel is only as tall as a few lines (CM-11).
globalStyle(`${chatPanel}[data-table-chat="watching"] ${chatLog}`, {
  height: "112px",
});
export const chatQuiet = style({ margin: "auto", fontStyle: "italic", color: "#bdb5a7" });
export const chatRefused = style({ margin: "0 0 7px", color: "#e8d6a8" });
/** The table-chat button, which carries a quiet dot while something is unread. */
export const chatButton = style({
  position: "relative",
  display: "inline-flex",
});
export const unreadDot = style({
  position: "absolute",
  top: "-2px",
  right: "-2px",
  width: "9px",
  height: "9px",
  borderRadius: "50%",
  background: "#f3d58a",
  boxShadow: "0 0 0 2px #0c1017, 0 0 8px rgba(243, 213, 138, 0.7)",
  pointerEvents: "none",
});

/** Match settings (S4-01). */
export const settings = style({
  display: "flex",
  flexDirection: "column",
  fontSize: "16px",
});
export const setting = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  minHeight: "46px",
});
export const settingName = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
});
export const settingControl = style({ width: "52%", minWidth: "120px" });
export const settingRule = style({
  borderTop: "1px solid rgba(215, 183, 124, 0.22)",
  padding: "10px 0",
  marginTop: "8px",
});
export const concedeEntry = style({
  appearance: "none",
  alignSelf: "stretch",
  textAlign: "center",
  border: "1px solid rgba(237, 118, 107, 0.42)",
  borderRadius: "7px",
  background: "rgba(237, 118, 107, 0.08)",
  marginTop: "14px",
  padding: "10px 14px",
  font: "inherit",
  color: "#f28b82",
  cursor: "pointer",
  selectors: {
    "&:hover": {
      borderColor: "rgba(242, 139, 130, 0.72)",
      background: "rgba(237, 118, 107, 0.16)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": { [coarse]: { minHeight: "44PX", minWidth: "44PX" } },
});
export const concedeFailed = style({ margin: "0 0 4px", color: "#f0b9ae" });
export const settingSectionHeading = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  margin: "10px 0 4px",
  paddingTop: "10px",
  borderTop: "1px solid rgba(215, 183, 124, 0.22)",
  fontSize: "12px",
  fontWeight: 600,
  letterSpacing: "0.09em",
  textTransform: "uppercase",
  color: "#bdb5a7",
});
export const devOnlyBadge = style({
  padding: "2px 6px",
  borderRadius: "4px",
  border: "1px solid rgba(189, 181, 167, 0.32)",
  background: "rgba(189, 181, 167, 0.1)",
  color: "#bdb5a7",
  fontSize: "10px",
  fontWeight: 600,
  letterSpacing: "0.08em",
});
export const settingStack = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  padding: "8px 0",
});
export const devOverlayBar = style({
  position: "absolute",
  left: "16px",
  bottom: "16px",
  zIndex: 12,
  display: "flex",
  alignItems: "center",
  gap: "8px",
  flexWrap: "wrap",
  pointerEvents: "auto",
});
export const devPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  padding: "5px 10px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.edge}`,
  background: t.color.surface,
  color: t.color.ink,
  fontSize: "12px",
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1.2,
});
export const devPillButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  padding: "5px 10px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.goldEdge}`,
  background: t.color.surface,
  color: t.color.gold,
  fontSize: "12px",
  fontWeight: 600,
  cursor: "pointer",
  selectors: {
    "&:hover": {
      borderColor: t.color.focus,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});
/** A player who conceded stays at the table without any action. */
export const watching = style({
  alignSelf: "stretch",
  margin: 0,
  textAlign: "center",
  fontStyle: "italic",
  fontSize: "20px",
  color: "#e9dfc6",
  textShadow: "0 1px 4px #000a",
});

/** Matches the normal application header's top-right utility spacing and alignment (without coins). */
export const matchGlobalTrailing = style({
  display: "flex",
  alignItems: "center",
  gap: "26px",
  paddingRight: "16px",
  color: "#f4ead2",
  selectors: {
    ':root[data-shell="compact"] &': {
      gap: "18px",
      paddingRight: "6px",
    },
  },
});

/** Circular modifier for match corner controls and the table overview toggle. */
export const circleHudButton = style({
  borderRadius: "50%",
});

/** Circular smoked-glass Atelier Messages/Notifications trigger beside the top-right account avatar. */
export const topRightCircleAction = style({
  position: "relative",
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "48px",
  height: "48px",
  padding: 0,
  flexShrink: 0,
  borderRadius: "50%",
  border: "1px solid rgba(215, 183, 124, 0.28)",
  background: "rgba(12, 16, 23, 0.84)",
  backdropFilter: "blur(14px)",
  boxShadow: "0 6px 18px rgba(0, 0, 0, 0.36)",
  color: "#f4ead2",
  cursor: "pointer",
  selectors: {
    "&:hover": {
      color: "#fff5dc",
      borderColor: "rgba(215, 183, 124, 0.56)",
      background: "rgba(20, 26, 36, 0.9)",
    },
    '&[aria-expanded="true"], &[aria-pressed="true"]': {
      color: "#fff5dc",
      borderColor: "#d7b77c",
      background:
        "linear-gradient(145deg, rgba(215, 183, 124, 0.28), rgba(16, 20, 28, 0.9))",
      boxShadow: "0 0 14px rgba(215, 183, 124, 0.32)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

/** Full-screen obsidian loading screen shown before any match HUD or 3D scene appears. */
export const matchLoadingOverlay = style({
  position: "fixed",
  inset: 0,
  zIndex: 120,
  display: "grid",
  placeItems: "center",
  padding: "32px 24px",
  background:
    "radial-gradient(circle at 50% 34%, #181c26 0%, #0e1017 58%, #08090d 100%)",
  color: "#f4ead2",
  opacity: 1,
  transition: "opacity 320ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    '&[data-ready="true"]': {
      opacity: 0,
      pointerEvents: "none",
    },
  },
});

export const matchLoadingInner = style({
  width: "min(820px, 94vw)",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "40px",
});

export const matchLoadingLogoWrap = style({
  display: "grid",
  placeItems: "center",
  filter: "drop-shadow(0 0 22px rgba(215, 183, 124, 0.38))",
});

export const matchLoadingLogo = style({
  width: "88px",
  height: "88px",
  objectFit: "contain",
});

/** Proportional seating layout with crisp thin cut dividers between players. */
export const loadingTableMap = style({
  width: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "24px",
});

export const loadingSeatRow = style({
  display: "flex",
  alignItems: "flex-start",
  justifyContent: "center",
  width: "100%",
});

export const loadingSeatCell = style({
  position: "relative",
  flex: "0 1 240px",
  display: "flex",
  justifyContent: "center",
  paddingInline: "22px",
});

/** Subtle short vertical cut divider between neighboring players. */
export const loadingSeatCut = style({
  position: "absolute",
  left: 0,
  top: "50%",
  width: "1px",
  height: "56px",
  transform: "translateY(-50%)",
  background:
    "linear-gradient(180deg, transparent, rgba(215, 183, 124, 0.28) 50%, transparent)",
});

/** Subtle horizontal hairline separating opposing sides of the table. */
export const loadingRowHairline = style({
  width: "min(560px, 82vw)",
  height: "1px",
  background:
    "linear-gradient(90deg, transparent, rgba(215, 183, 124, 0.24) 22%, rgba(215, 183, 124, 0.24) 78%, transparent)",
});

export const loadingSeat = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "8px",
  width: "160px",
  textAlign: "center",
});

export const loadingSeatAvatar = style({
  width: "96px",
  height: "96px",
  display: "grid",
  placeItems: "center",
  filter: "drop-shadow(0 10px 22px rgba(0, 0, 0, 0.6))",
});

export const loadingSeatName = style({
  fontSize: "15px",
  lineHeight: 1.2,
  letterSpacing: "0.02em",
  color: "#e9dfc6",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  maxWidth: "100%",
  selectors: {
    [`${loadingSeat}[data-viewer="true"] &`]: {
      color: "#f6dfaa",
      fontWeight: 600,
    },
  },
});

/** League-style per-player load progress track beneath each seat portrait. */
export const loadingBarTrack = style({
  width: "112px",
  height: "5px",
  borderRadius: "999px",
  background: "rgba(255, 255, 255, 0.1)",
  border: "1px solid rgba(215, 183, 124, 0.2)",
  overflow: "hidden",
});

export const loadingBarFill = style({
  display: "block",
  height: "100%",
  borderRadius: "999px",
  background: "linear-gradient(90deg, #b89452 0%, #f1d9a2 100%)",
  transition: "width 180ms ease-out",
  selectors: {
    '&[data-complete="true"]': {
      background: "linear-gradient(90deg, #5ec7c4 0%, #8ff0ea 100%)",
    },
  },
});

export const loadingSeatStatus = style({
  fontSize: "11px",
  letterSpacing: "0.05em",
  textTransform: "uppercase",
  fontVariantNumeric: "tabular-nums",
  color: "rgba(233, 223, 198, 0.62)",
  selectors: {
    [`${loadingSeat}[data-seat-ready="true"] &`]: {
      color: "#8ff0ea",
    },
  },
});

/* Option A: Single-Row Obsidian Pill Rail (Bottom-Right Turn/Phase Dock) --- */

export const turnRailWrap = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-end",
  gap: "8px",
  maxWidth: "100%",
});

export const turnRailMetaRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "8px",
  flexWrap: "wrap",
});

export const turnRailStatus = style({
  padding: "4px 11px",
  borderRadius: "999px",
  border: "1px solid rgba(215, 183, 124, 0.24)",
  background: "rgba(11, 14, 21, 0.82)",
  backdropFilter: "blur(10px)",
  color: "#e6dcc7",
  fontSize: "12px",
  lineHeight: 1.2,
  letterSpacing: "0.02em",
});

export const turnRailSecondaryBtn = style({
  appearance: "none",
  padding: "6px 14px",
  borderRadius: "999px",
  border: "1px solid rgba(215, 183, 124, 0.36)",
  background: "rgba(15, 20, 29, 0.88)",
  backdropFilter: "blur(12px)",
  color: "#f2e6cf",
  fontSize: "12px",
  fontWeight: 600,
  letterSpacing: "0.03em",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(232, 198, 132, 0.68)",
      background: "rgba(24, 30, 42, 0.94)",
    },
    "&:disabled": {
      opacity: 0.48,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const turnRailPill = style({
  display: "inline-flex",
  alignItems: "center",
  width: "max-content",
  maxWidth: "calc(100vw - 32px)",
  gap: "12px",
  padding: "6px 6px 6px 16px",
  borderRadius: "999px",
  border: "1px solid rgba(215, 183, 124, 0.34)",
  background: "rgba(11, 14, 21, 0.88)",
  backdropFilter: "blur(14px)",
  boxShadow:
    "0 12px 30px rgba(0, 0, 0, 0.56), inset 0 1px 0 rgba(255, 244, 214, 0.08)",
});

export const turnRailCopy = style({
  display: "flex",
  flexDirection: "column",
  gap: "1px",
  minWidth: "74px",
  textAlign: "left",
});

export const turnRailWho = style({
  fontSize: "12.5px",
  fontWeight: 600,
  color: "#f6ead1",
  lineHeight: 1.15,
  whiteSpace: "nowrap",
});

export const turnRailPhase = style({
  fontSize: "11px",
  color: "#d7b77c",
  letterSpacing: "0.02em",
  lineHeight: 1.15,
  whiteSpace: "nowrap",
});

export const turnRailPhases = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  listStyle: "none",
  margin: 0,
  padding: "0 10px",
  borderLeft: "1px solid rgba(215, 183, 124, 0.18)",
  borderRight: "1px solid rgba(215, 183, 124, 0.18)",
  height: "28px",
});

export const turnRailStep = style({
  display: "grid",
  placeItems: "center",
});

export const turnRailPip = style({
  position: "relative",
  width: "26px",
  height: "26px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  color: "rgba(235, 224, 200, 0.4)",
  cursor: "default",
  selectors: {
    '&[data-active="true"]': {
      color: "#fff4d6",
    },
  },
});

export const turnRailPipGlow = style({
  position: "absolute",
  inset: 0,
  borderRadius: "50%",
  background: "rgba(215, 183, 124, 0.22)",
  boxShadow:
    "inset 0 0 0 1px rgba(232, 198, 132, 0.74), 0 0 12px rgba(215, 183, 124, 0.34)",
});

export const turnRailPrimaryBtn = style({
  appearance: "none",
  border: "1px solid rgba(246, 224, 174, 0.8)",
  background: "linear-gradient(180deg, #ecd6a1 0%, #c6a05d 100%)",
  color: "#18130b",
  fontSize: "13px",
  fontWeight: 700,
  letterSpacing: "0.03em",
  padding: "9px 20px",
  borderRadius: "999px",
  minWidth: "82px",
  whiteSpace: "nowrap",
  cursor: "pointer",
  boxShadow: "0 4px 14px rgba(0, 0, 0, 0.42)",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "linear-gradient(180deg, #f5e2b4 0%, #d2ae6b 100%)",
    },
    "&:disabled": {
      opacity: 0.48,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const turnRailWaitLabel = style({
  padding: "0 14px 0 6px",
  fontSize: "12px",
  fontStyle: "italic",
  color: "rgba(233, 223, 198, 0.64)",
  whiteSpace: "nowrap",
});
