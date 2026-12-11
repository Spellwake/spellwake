import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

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
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  cursor: "pointer",
  whiteSpace: "nowrap",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.chrome.selectedBorder,
      background: t.glass.elevated,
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
export const chatQuiet = style({ margin: "auto", fontStyle: "italic", color: "#bdb5a7" });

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
/** Matches the mirrored top-left utility spacing and alignment (without coins). */
export const matchGlobalTrailing = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  color: t.ink.ivory,
});
