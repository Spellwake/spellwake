import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerBottom } from "@spellwake/ui/tokens";
import { dividerTokens } from "@spellwake/ui/dividers";
import { destinationLink } from "../../components/shell/shell.css";
import { settleTransition, standardMotion } from "@spellwake/ui/motion";

const phone = "screen and (max-width: 720px)";

export const root = style({
  position: "relative",
  isolation: "isolate",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  background: t.glass.recessed,
  color: t.ink.primary,
  fontFamily: t.font.face,
  overflow: "hidden",
});

export const backdrop = style({
  position: "absolute",
  inset: 0,
  zIndex: -1,
  overflow: "hidden",
  pointerEvents: "none",
});

export const backdropImg = style({
  width: "100%",
  height: "100%",
  objectFit: "cover",
  filter: "blur(18px) saturate(0.85)",
  transform: "scale(1.08)",
  opacity: 0.32,
});

globalStyle(`${backdrop}::after`, {
  content: '""',
  position: "absolute",
  inset: 0,
  background:
    "linear-gradient(180deg, rgba(10,13,20,0.68) 0%, rgba(10,13,20,0.88) 46%, rgba(10,13,20,0.97) 100%)",
});

export const cardListLink = style([
  destinationLink,
  {
    gap: t.space.xs,
    marginLeft: "auto",
  },
]);

export const scroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  padding: `${t.space.xl} ${t.space.lg} 3rem`,
  "@media": {
    [phone]: { padding: `${t.space.md} ${t.space.md} ${t.space.xl}` },
  },
});

export const shell = style({
  width: "100%",
  maxWidth: "62rem",
  marginInline: "auto",
  display: "grid",
  gap: t.space.xl,
});

export const hero = style({
  display: "grid",
  gridTemplateColumns: "minmax(220px, 280px) minmax(0, 1fr)",
  gap: t.space.xl,
  alignItems: "center",
  padding: t.space.xl,
  borderRadius: t.radius.lg,
  background: t.glass.panel,
  border: `1px solid ${t.glass.border}`,
  "@media": {
    [phone]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      textAlign: "center",
      padding: t.space.lg,
      gap: t.space.md,
    },
  },
});

export const heroFan = style({
  display: "grid",
  placeItems: "center",
});

export const heroInfo = style({
  display: "grid",
  gap: t.space.md,
  minWidth: 0,
  "@media": {
    [phone]: { justifyItems: "center" },
  },
});

export const title = style({
  margin: 0,
  fontFamily: t.font.display,
  fontWeight: 500,
  fontSize: t.type.hero,
  lineHeight: 1.15,
  color: t.ink.primary,
  overflowWrap: "anywhere",
  "@media": { [phone]: { fontSize: t.type.xl } },
});

export const meta = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: t.space.sm,
  color: t.ink.gold,
  fontSize: t.type.sm,
  fontWeight: 500,
  "@media": { [phone]: { justifyContent: "center" } },
});

export const dot = style({
  color: t.ink.muted,
});

export const heroActions = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: t.space.sm,
  "@media": { [phone]: { justifyContent: "center", width: "100%" } },
});

export const codeBox = style({
  width: "256px",
  "@media": { [phone]: { width: "100%", maxWidth: "280px" } },
});

export const surface = style({
  padding: t.space.xl,
  borderRadius: t.radius.lg,
  background: t.glass.panel,
  border: `1px solid ${t.glass.border}`,
  "@media": { [phone]: { padding: t.space.md } },
});

export const rulesGrid = style({
  display: "grid",
  gap: 0,
});

export const ruleRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(110px, 24%) minmax(0, 1fr)",
  gap: t.space.md,
  paddingBlock: t.space.md,
  borderTop: "1px solid transparent",
  borderImage: dividerTokens.cutX + " 1",
  alignItems: "start",
  fontSize: t.type.md,
  ":first-child": { borderTop: 0, paddingTop: 0 },
  ":last-child": { paddingBottom: 0 },
  "@media": {
    [phone]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: t.space.xs,
    },
  },
});

export const ruleLabel = style({
  color: t.ink.secondary,
  fontSize: t.type.sm,
});

export const setChips = style({
  display: "flex",
  flexWrap: "wrap",
  gap: t.space.xs,
});

export const setChip = style({
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.xs,
  padding: `4px ${t.space.sm}`,
  borderRadius: t.radius.sm,
  background: t.glass.control,
  border: `1px solid ${t.glass.border}`,
  fontSize: t.type.sm,
  color: t.ink.primary,
});

export const timeline = style({
  display: "grid",
  gap: t.space.md,
});

export const revisionCard = style({
  padding: t.space.md,
  borderRadius: t.radius.md,
  background: t.glass.control,
  border: `1px solid ${t.glass.border}`,
  display: "grid",
  gap: t.space.sm,
});

export const revisionHeader = style([
  dividerBottom,
  {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    justifyContent: "space-between",
    gap: t.space.sm,
    paddingBottom: t.space.sm,
  },
]);

export const revisionTitle = style({
  display: "flex",
  alignItems: "center",
  gap: t.space.sm,
  fontWeight: 600,
  color: t.ink.primary,
  fontSize: t.type.md,
});

export const versionBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: `2px ${t.space.sm}`,
  borderRadius: t.radius.pill,
  background: t.status.warningFill,
  color: t.ink.goldBright,
  fontSize: t.type.xs,
  fontWeight: 600,
  fontFamily: t.font.mono,
});

export const revisionDate = style({
  color: t.ink.muted,
  fontSize: t.type.xs,
});

export const diffList = style({
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "grid",
  gap: t.space.xs,
});

export const diffItem = style({
  display: "flex",
  alignItems: "baseline",
  gap: t.space.xs,
  fontSize: t.type.sm,
  color: t.ink.secondary,
  selectors: {
    '&[data-kind="added"]': { color: t.status.liveInk },
    '&[data-kind="removed"]': { color: t.status.dangerInk },
  },
});

export const diffMarker = style({
  fontFamily: t.font.mono,
  fontWeight: 700,
  width: "1ch",
  flexShrink: 0,
});

export const centerState = style({
  flex: 1,
  minHeight: "20rem",
  display: "grid",
  placeItems: "center",
  padding: t.space.xl,
});

export const tabRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: t.space.md,
});

export const mobileTabs = style({
  display: "none",
  "@media": {
    [phone]: { display: "block", width: "160px", alignSelf: "center" },
  },
});

export const desktopTabs = style({
  display: "flex",
  "@media": {
    [phone]: { display: "none" },
  },
});

export const externalPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.xs,
  padding: `6px ${t.space.sm}`,
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  color: t.ink.primary,
  textDecoration: "none",
  fontSize: t.type.sm,
  fontWeight: 500,
  "@media": {
    [standardMotion]: {
      transition: `border-color ${settleTransition}, color ${settleTransition}`,
    },
  },
  ":hover": {
    borderColor: t.ink.gold,
    color: t.ink.goldBright,
  },
  ":focus-visible": {
    outline: `2px solid ${t.color.focus}`,
    outlineOffset: "2px",
  },
});
