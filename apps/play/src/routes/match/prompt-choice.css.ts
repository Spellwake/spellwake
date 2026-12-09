import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const header = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: t.space.xs,
});

export const categoryBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: `2px ${t.space.xs}`,
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.edge}`,
  background: t.color.surface,
  color: t.color.muted,
  fontSize: t.font.hint,
  lineHeight: 1.2,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-category="tabletop-honor-system"]': {
      borderColor: t.color.goldEdge,
      color: t.color.gold,
      background: t.color.emphasis,
    },
  },
});

export const promptCopy = style({
  margin: 0,
  fontSize: t.font.small,
  color: t.color.ink,
  lineHeight: 1.4,
});

export const promptHint = style({
  margin: 0,
  fontSize: t.font.hint,
  color: t.color.muted,
});

export const pileSummary = style({
  display: "flex",
  flexWrap: "wrap",
  gap: t.space.sm,
  fontSize: t.font.hint,
  color: t.color.muted,
  fontVariantNumeric: "tabular-nums",
});

export const subGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: t.space.xs,
  paddingTop: t.space.xs,
  borderTop: `1px solid ${t.color.edge}`,
});
