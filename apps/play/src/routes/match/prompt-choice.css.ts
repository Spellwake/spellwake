import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const categoryBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: `2px ${t.space.xs}`,
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.edge}`,
  background: t.color.surface,
  color: t.ink.secondary,
  fontSize: t.type.lg,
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
  fontSize: t.type.xl,
  color: t.color.ink,
  lineHeight: 1.4,
});

export const promptHint = style({
  margin: 0,
  fontSize: t.type.xl,
  color: t.ink.secondary,
});

export const results = style({
  display: "grid",
  gap: t.space.sm,
  gridTemplateColumns: "repeat(auto-fit,minmax(min(240PX,100%),1fr))",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  padding: t.space.xs,
  maxHeight: "32dvh",
});
export const result = style({
  selectors: {
    "&&": {
      height: "auto",
      whiteSpace: "normal",
      minHeight: "max(44PX,6dvh)",
      fontSize: t.type.xl,
      borderRadius: t.radius.lg,
    },
    "&&[aria-pressed=true]": {
      borderColor: t.status.infoInk,
      background: t.status.infoFill,
    },
  },
});

export const subGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: t.space.xs,
  paddingTop: t.space.xs,
  borderTop: `1px solid ${t.color.edge}`,
});
