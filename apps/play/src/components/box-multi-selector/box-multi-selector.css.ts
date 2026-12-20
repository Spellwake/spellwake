import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../shell/shell.css";

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const root = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
});

export const list = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  maxHeight: "min(44dvh, 360px)",
  overflowY: "auto",
  overscrollBehavior: "contain",
  paddingRight: "2px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

export const optionRow = style({
  appearance: "none",
  width: "100%",
  display: "flex",
  alignItems: "center",
  gap: "14px",
  padding: "10px 14px",
  borderRadius: t.radius.lg,
  border: "1px solid rgba(255, 255, 255, 0.08)",
  backgroundColor: "rgba(255, 255, 255, 0.035)",
  color: t.ink.ivory,
  textAlign: "left",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: "background-color 140ms ease, border-color 140ms ease",
    },
  },
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(255, 255, 255, 0.18)",
      backgroundColor: "rgba(255, 255, 255, 0.055)",
    },
    '&[aria-selected="true"]': {
      backgroundColor: t.chrome.selected,
      borderColor: t.chrome.selectedBorder,
    },
    '&[aria-selected="true"]:hover:not(:disabled)': {
      borderColor: t.ink.gold,
    },
    "&:disabled": {
      opacity: 0.48,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});

export const boxStill = style({
  width: "48px",
  height: "48px",
  objectFit: "contain",
  flexShrink: 0,
  display: "block",
  filter: "drop-shadow(0 4px 8px rgba(0, 0, 0, 0.48))",
});

export const optionText = style({
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "3px",
});

export const optionTitle = style({
  font: `500 ${t.type.lg}/1.25 ${shellTokens.serif}`,
  color: t.ink.ivory,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const optionSubtitle = style({
  font: `400 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const trailingBadge = style({
  flexShrink: 0,
  display: "inline-flex",
  alignItems: "center",
});

export const issueBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "3px 8px",
  borderRadius: t.radius.pill,
  backgroundColor: t.status.dangerFill,
  border: `1px solid ${t.status.dangerBorder}`,
  font: `600 ${t.type.xs}/1.1 ${t.font.face}`,
  color: t.status.dangerInk,
  whiteSpace: "nowrap",
});

export const checkBadge = style({
  width: "22px",
  height: "22px",
  borderRadius: t.radius.pill,
  border: "1px solid rgba(255, 255, 255, 0.16)",
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  color: t.ink.inverse,
  "@media": {
    [standardMotion]: {
      transition:
        "background-color 140ms ease, border-color 140ms ease, color 140ms ease",
    },
  },
  selectors: {
    '&[data-selected="true"]': {
      backgroundColor: t.ink.gold,
      borderColor: t.ink.goldBright,
    },
  },
});

export const emptyWrap = style({
  display: "grid",
  placeItems: "center",
  padding: "8px 12px 12px",
});
