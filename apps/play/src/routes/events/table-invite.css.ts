import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

export const body = style({
  display: "flex",
  flexDirection: "column",
  gap: "22px",
});
export const label = style({
  display: "block",
  margin: "0 0 10px",
  fontSize: t.type.md,
  fontWeight: 500,
  color: t.ink.primary,
});
export const row = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
});
export const fill = style({ minWidth: 0, flex: 1 });
export const copyButton = style({ flexShrink: 0 });
export const copyLabel = style({
  display: "inline-grid",
  placeItems: "center",
});
export const copyText = style({
  gridArea: "1 / 1",
  selectors: {
    '&[data-hidden="true"]': {
      visibility: "hidden",
    },
  },
});
export const friends = style({
  display: "flex",
  flexDirection: "column",
  borderTop: "1px solid " + t.glass.divider,
  paddingTop: "18px",
});
export const list = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  overflowY: "auto",
  maxHeight: "min(40dvh, 340px)",
  marginTop: "10px",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(255, 255, 255, 0.18) transparent",
});
export const emptyWell = style({
  display: "grid",
  placeItems: "center",
  padding: "8px 12px 12px",
});
export const friend = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  width: "100%",
  padding: "10px 12px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  borderRadius: t.radius.lg,
  background: "rgba(255, 255, 255, 0.035)",
  color: t.ink.ivory,
  selectors: {
    "&:hover": {
      borderColor: "rgba(255, 255, 255, 0.18)",
      background: "rgba(255, 255, 255, 0.055)",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: "background-color 140ms ease, border-color 140ms ease",
    },
  },
});
export const friendIdentity = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
  flex: 1,
});
export const portraitPlaceholder = style({
  display: "inline-block",
  borderRadius: "50%",
  flexShrink: 0,
  border: "1px solid rgba(255, 255, 255, 0.1)",
  background: "rgba(255, 255, 255, 0.05)",
});
export const name = style({
  overflow: "hidden",
  whiteSpace: "nowrap",
  textOverflow: "ellipsis",
  font: `500 ${t.type.lg}/1.25 ${shellTokens.serif}`,
  color: t.ink.ivory,
});
export const statusTag = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: "6px 10px",
  borderRadius: t.radius.pill,
  border: "1px solid rgba(255, 255, 255, 0.09)",
  background: "rgba(255, 255, 255, 0.03)",
  fontSize: t.type.sm,
  fontWeight: 500,
  color: t.ink.muted,
  flexShrink: 0,
  selectors: {
    '&[data-invited="true"]': {
      borderColor: "rgba(215, 183, 124, 0.28)",
      background: "rgba(215, 183, 124, 0.08)",
      color: t.ink.gold,
    },
  },
});
export const muted = style({
  fontSize: t.type.sm,
  color: t.ink.muted,
  flexShrink: 0,
});
