import { artDrift } from "../../components/shell/backdrop.css";
import { destinationLink } from "../../components/shell/shell.css";
import {
  navigationGlass,
  glassEdge,
  solid,
} from "../../components/shell/glass.css";
import {
  standardMotion,
  settleTransition,
  feedbackTransition,
} from "@spellwake/ui/motion";
import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  dividerRight,
  dividerBottom,
  dividerBottomUnlessLast,
} from "@spellwake/ui/tokens";

export const phone = "screen and (max-width: 660px)";
const tablet = "screen and (max-width: 940px)";
const between = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: t.space.md,
} as const;
const serif = {
  fontFamily: t.font.display,
  fontWeight: 500,
  lineHeight: 1.2,
  color: t.ink.primary,
} as const;
export const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "3px",
};
// Keep the reading surface proportional on large displays without scaling the painting.
const desktopScale = "clamp(1, min(100vw / 1640PX, 100vh / 940PX), 3.25)";

export const bar = style({ zoom: desktopScale });
globalStyle(`${bar} nav`, { "@media": { [tablet]: { display: "none" } } });
export const mobileNav = style({
  display: "none",
  "@media": {
    [tablet]: {
      display: "block",
      marginLeft: "auto",
      alignSelf: "center",
      minWidth: 0,
      width: "min(70%,260px)",
    },
  },
});
export const cardListLink = style([
  destinationLink,
  {
    gap: t.space.xs,
    "@media": {
      [tablet]: { fontSize: t.type.lg, paddingInline: t.space.sm },
    },
  },
]);

const panelInset = "3dvh";
export const page = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  padding: `${panelInset} 3.4%`,
  // Center the panel 60% up the viewport. The spacer shrinks first when
  // the header and panel need more room, keeping the top edge accessible.
  "::after": {
    content: '""',
    flexBasis: `calc(2 * (60dvh - ${panelInset}) - 100%)`,
  },
  color: t.ink.secondary,
  font: `500 ${t.type.lg}/1.6 ${t.font.face}`,
  "@media": {
    [tablet]: { padding: "26px 4%", "::after": { display: "none" } },
    // Keep the credit clear of the scrolling rules on small screens.
    [`${tablet}, screen and (max-height: 840px)`]: { marginBottom: "32PX" },
  },
});
globalStyle(`${page} :is(h1,h2,h3,p,ul,dl,dd)`, { margin: 0 });
globalStyle(`${page} :is(button,summary):focus-visible`, focus);
export const spread = style({
  zoom: desktopScale,
  containerType: "inline-size",
  display: "grid",
  gridTemplateColumns: "43.1% minmax(0,1fr)",
  gridTemplateRows: "minmax(0,1fr)",
  height: "clamp(704px,72.3dvh,946px)",
  margin: "auto",
  width: "min(100%,2020px)",
  flexShrink: 0,
  borderRadius: `calc(${t.radius.xl} * 2.25)`,
  border: `1px solid ${t.glass.border}`,
  boxShadow: `${t.shadow.panel},inset 0 1px 5px ${glassEdge}`,
  overflow: "hidden",
  "@media": {
    [tablet]: {
      gridTemplateColumns: "minmax(0,1fr)",
      gridTemplateRows: "auto",
      height: "auto",
      borderRadius: t.radius.xl,
    },
  },
});
export const backdrop = style({
  position: "absolute",
  isolation: "isolate",
  inset: 0,
  overflow: "hidden",
  pointerEvents: "none",
  background: t.ink.inverse,
  "::after": {
    content: '""',
    position: "absolute",
    inset: 0,
    /* token-allow: vignette the outer edges without blurring the painting */
    background:
      "radial-gradient(ellipse at 46% 44%,transparent 40%,rgba(12,10,17,.52) 100%)",
  },
});
export const artistLink = style({
  position: "relative",
  color: "inherit",
  textDecoration: "none",
  ":focus-visible": focus,
  "::before": {
    content: '""',
    position: "absolute",
    inset: "100% 0 auto",
    height: "1PX",
    background: "currentColor",
    transform: "scaleX(0)",
    transformOrigin: "left",
  },
  "::after": {
    content: '""',
    position: "absolute",
    inset: "-5.5PX -4PX -8PX",
  },
  selectors: {
    "&:is(:hover, :focus-visible)::before": { transform: "scaleX(1)" },
  },
  "@media": {
    [standardMotion]: { "::before": { transition: "transform 0.25s ease-out" } },
  },
});
export const painting = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  objectPosition: "center top",
  "@media": {
    [standardMotion]: { animation: `${artDrift} reverse` },
    [tablet]: {
      objectPosition: "42% center",
      height: "max(680px,80vw)",
      maskImage: "linear-gradient(black 70%,transparent)",
    },
  },
});
const panelFrost = `blur(calc(11px * (1 - ${solid})))`;
const panelGlass = {
  ...navigationGlass,
  backdropFilter: panelFrost,
  WebkitBackdropFilter: panelFrost,
};
export const caption = style([
  dividerRight,
  {
    display: "flex",
    flexDirection: "column",
    alignItems: "flex-start",
    padding: "11.8% 7% 5% 11%",
    color: t.ink.ivory,
    fontFamily: t.font.display,
    fontSize: "5.02cqw",
    textShadow: `0 2px 12px ${t.ink.inverse}`,
    /* token-allow: shade text locally and keep the lower illustration clear */
    background:
      "radial-gradient(ellipse 102% 94% at 10% 22%,rgba(14,13,15,.80) 0%,rgba(19,16,18,.58) 49%,transparent 79%)",
    "::before": {
      content: '""',
      position: "absolute",
      inset: "0 0 0 auto",
      width: "13%",
      ...panelGlass,
      maskImage: "linear-gradient(90deg,transparent,black)",
    },
    "@media": {
      [tablet]: {
        minHeight: "max(510px,58vw)",
        fontSize: "clamp(56px,10cqw,84px)",
        padding: "7%",
        "::before": { display: "none" },
        "::after": { display: "none" },
      },
    },
  },
]);
// Overlap soft masks so the frost thins gradually, ending above the figure.
function blurLayer(radius: number, start: number, end: number) {
  const filter = `blur(calc(${radius}PX * (1 - ${solid})))`;
  return style({
    position: "absolute",
    inset: "0 0 auto",
    height: `${end}%`,
    pointerEvents: "none",
    backdropFilter: filter,
    WebkitBackdropFilter: filter,
    maskImage: `linear-gradient(black ${(start / end) * 100}%, transparent)`,
    "@media": {
      "(prefers-reduced-transparency: reduce), (prefers-contrast: more), (forced-colors: active)":
        {
          display: "none",
        },
    },
  });
}
export const captionBlur = [
  blurLayer(1.3, 45, 68),
  blurLayer(3, 25, 53),
  blurLayer(7, 4, 37),
];
globalStyle(`${caption} > div`, { position: "relative" });
globalStyle(`${caption}[data-compact=true]`, {
  "@media": {
    [tablet]: {
      minHeight: "clamp(138px,26vw,220px)",
      justifyContent: "center",
      paddingBlock: t.space.lg,
      background: `linear-gradient(105deg, ${t.glass.elevated}, ${t.glass.control} 50%, transparent)`,
    },
  },
});
export const masthead = style({
  display: "grid",
  maxWidth: "100%",
});
export const name = style({
  ...serif,
  letterSpacing: "-.01em",
  fontSize: "1em",
  fontWeight: 600,
});
export const tagline = style({
  // Let the title set the width, with equal space for the two tapered cuts.
  contain: "inline-size",
  display: "grid",
  gridTemplateColumns: "1fr auto 1fr",
  alignItems: "center",
  gap: ".38em",
  textAlign: "center",
  fontSize: ".27em",
  fontStyle: "italic",
  fontWeight: 400,
  lineHeight: 1.33,
  textWrap: "balance",
  paddingBlock: "0.4cqw 1.4cqw",
  "@media": {
    [tablet]: { paddingBlock: "5px 20px" },
  },
});
globalStyle(`${tagline} [role=separator]`, { backgroundSize: "160% 100%" });
globalStyle(`${tagline} [role=separator]:last-child`, {
  backgroundPosition: "right",
});
globalStyle(`${caption}[data-compact=true] ${tagline}`, {
  "@media": { [tablet]: { display: "none" } },
});
export const surface = {
  border: `1px solid ${t.glass.border}`,
  borderRadius: t.radius.lg,
  background: `color-mix(in srgb, ${t.glass.control} 70%, transparent)`,
} as const;
export const calendar = style({
  ...surface,
  contain: "inline-size",
  display: "grid",
  gridTemplateColumns: "minmax(0,1fr)",
  textAlign: "center",
  marginTop: ".14em",
  padding: `${t.space.md} ${t.space.md} 0`,
  "@media": { [phone]: { paddingInline: t.space.sm } },
});
export const season = style({
  fontSize: `max(${t.type.lg},.305em)`,
  fontWeight: 500,
  letterSpacing: ".025em",
  lineHeight: 1.4,
  paddingBottom: ".5em",
  textWrap: "balance",
});
export const next = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  alignItems: "center",
  gap: ".12em .6em",
  border: 0,
  padding: ".85em 0",
  fontFamily: t.font.face,
  fontSize: `max(${t.type.md},.235em)`,
  fontWeight: 500,
  color: t.ink.secondary,
  textShadow: "inherit",
  background: "transparent",
  cursor: "pointer",
  ":hover": { color: t.ink.ivory },
});
globalStyle(`${next} time`, {
  ...serif,
  display: "inline-flex",
  alignItems: "center",
  gap: ".18em",
  fontSize: "1.15em",
  color: t.ink.goldBright,
  whiteSpace: "nowrap",
});
globalStyle(`${next} svg`, {
  "@media": {
    [standardMotion]: { transition: `transform ${feedbackTransition}` },
  },
});
globalStyle(`${next}:is(:hover,:focus-visible) svg`, {
  "@media": { [standardMotion]: { transform: "translateX(.16em)" } },
});
export const content = style({
  ...panelGlass,
  background: `color-mix(in srgb,${t.glass.panel} 65%,${navigationGlass.background})`,
  overflowY: "auto",
  display: "grid",
  gridTemplateColumns: "minmax(0,1fr)",
  alignContent: "start",
  gap: "2.28cqw",
  padding: "2.8cqw 3.9cqw 2cqw 4.25cqw",
  overflowWrap: "anywhere",
  ":focus-visible": { ...focus, outlineOffset: "-4px" },
  "@media": {
    "screen and (min-aspect-ratio: 17/10)": {
      gap: "1.55cqw",
      paddingBlock: "1.95cqw",
    },
    [tablet]: { overflowY: "visible", padding: "34px 6%", gap: "32px" },
  },
});
export const sectionArrival = keyframes({
  from: { opacity: 0, transform: "translateY(5px)" },
  to: { opacity: 1, transform: "translateY(0)" },
});
globalStyle(`${content} > *`, {
  "@media": {
    [standardMotion]: { animation: `${sectionArrival} ${settleTransition}` },
  },
});
export const heading = style({
  ...serif,
  overflowWrap: "normal",
  fontSize: "max(30px,2.47cqw)",
  fontWeight: 600,
  display: "flex",
  gap: t.space.lg,
  alignItems: "center",
  paddingBottom: "1.1cqw",
  letterSpacing: ".002em",
  "@media": { [tablet]: { paddingBottom: t.space.lg } },
});
globalStyle(`${heading} [role=separator][data-tone]`, {
  flex: 1,
  backgroundSize: "140% 100%",
  backgroundPosition: "right center",
});
export const pair = style({ ...between, minWidth: 0 });
export const sets = style({
  padding: 0,
  listStyle: "none",
  columnCount: 2,
  columnGap: "7%",
  "@media": { [phone]: { columnCount: 1 } },
});
globalStyle(`${sets} li`, {
  ...serif,
  breakInside: "avoid",
  minHeight: "3.9cqw",
  fontSize: "max(18px,1.45cqw)",
  paddingBlock: t.space.xs,
  fontWeight: 400,
  gap: t.space.sm,
  "@media": {
    "screen and (min-aspect-ratio: 17/10)": { minHeight: "3.48cqw" },
    [tablet]: { minHeight: "50px", fontSize: t.type.xl },
  },
});
globalStyle(`${sets} li span span`, { whiteSpace: "normal", lineHeight: 1.2 });
globalStyle(`${sets} img`, {
  width: "max(28px,2.64cqw)",
  height: "max(28px,2.64cqw)",
  marginRight: ".8cqw",
  opacity: 1,
});
export const code = style({
  flexShrink: 0,
  whiteSpace: "nowrap",
  fontFamily: t.font.face,
  fontSize: "max(15px,1.03cqw)",
  color: t.ink.secondary,
  fontVariantNumeric: "tabular-nums",
});
export const rules = style({ display: "grid" });
globalStyle(`${rules} > div`, {
  ...serif,
  display: "grid",
  gridTemplateColumns: "40% 1fr",
  alignItems: "center",
  fontSize: "max(19px,1.57cqw)",
  fontWeight: 400,
  minHeight: "2.92cqw",
  "@media": {
    "screen and (min-aspect-ratio: 17/10)": { minHeight: "2.66cqw" },
    [tablet]: {
      minHeight: "46px",
      gridTemplateColumns: "53% 1fr",
      fontSize: t.type.lg,
    },
  },
});
globalStyle(`${rules} dd`, {
  fontFamily: t.font.face,
  fontSize: ".93em",
  fontWeight: 500,
});
export const philosophy = style({});
export const subheading = style({
  ...serif,
  display: "flex",
  gap: t.space.md,
  alignItems: "center",
  fontSize: `max(${t.type.xl},1.65cqw)`,
  paddingBottom: t.space.md,
});
globalStyle(`${subheading} [role=separator]`, {
  flex: 1,
  backgroundSize: "140% 100%",
  backgroundPosition: "right center",
});
globalStyle(`${philosophy} p`, {
  fontSize: `max(${t.type.lg},1.14cqw)`,
  fontWeight: 400,
});
export const principles = style({
  display: "grid",
  gap: t.space.sm,
  maxWidth: "70ch",
  paddingLeft: t.space.lg,
  fontSize: `max(${t.type.lg},1.14cqw)`,
  fontWeight: 400,
  lineHeight: 1.58,
});
globalStyle(`${principles} li::marker`, {
  color: t.ink.gold,
});
globalStyle(`${philosophy} strong`, {
  color: t.ink.primary,
  fontWeight: 600,
});
export const legend = style({
  font: `500 ${t.type.md}/1.4 ${t.font.face}`,
  color: t.ink.secondary,
  textWrap: "balance",
  letterSpacing: ".025em",
});
globalStyle(`${heading} ${legend}`, { maxWidth: "46%", textAlign: "right" });
export const emptyList = style([
  legend,
  { display: "flex", alignItems: "center", gap: t.space.sm },
]);
globalStyle(`${emptyList} svg`, { flexShrink: 0 });
export const columns = style({
  display: "grid",
  gridTemplateColumns: "minmax(0,1fr)",
});
export const thumbnail = style({
  width: "max(70px,5cqw)",
  aspectRatio: "1.5",
  objectFit: "cover",
  borderRadius: t.radius.sm,
});
export const title = style({
  ...serif,
  fontSize: `max(${t.type.xl},1.55cqw)`,
  lineHeight: 1.28,
});
export const gold = style({
  color: t.ink.gold,
  fontSize: `max(${t.type.md},1.1cqw)`,
  fontWeight: 600,
});
globalStyle(`${content} p:not(${legend})`, {
  maxWidth: "70ch",
  lineHeight: 1.62,
});
globalStyle(`${content} :is(p,dl,h3) + p`, { marginTop: t.space.sm });
export const list = style({
  display: "grid",
  gridTemplateColumns: "repeat(2,minmax(0,1fr))",
  gap: t.space.md,
  "@media": { [phone]: { gridTemplateColumns: "minmax(0,1fr)" } },
});
export const watch = style({
  ...surface,
  position: "relative",
  isolation: "isolate",
  display: "flex",
  alignItems: "center",
  overflow: "hidden",
  cursor: "pointer",
  padding: 0,
  textAlign: "left",
  minHeight: "max(62px,4.6cqw)",
  color: t.ink.primary,
  ":hover": { borderColor: t.ink.secondary, color: t.ink.ivoryHover },
});
// Keep the crop and feathered edge fixed while the artwork moves underneath.
export const watchArt = style({
  width: "39%",
  position: "absolute",
  inset: 0,
  overflow: "hidden",
  pointerEvents: "none",
  maskImage: "linear-gradient(90deg,black 53%,transparent)",
  zIndex: -1,
});
globalStyle(`${watchArt} img`, {
  display: "block",
  width: "100%",
  height: "100%",
  borderRadius: 0,
  objectPosition: "50% 28%",
  "@media": {
    [standardMotion]: {
      willChange: "transform",
      transition: "transform 240ms ease-out",
    },
  },
});
globalStyle(`${watch}:is(:hover,:focus-visible) ${watchArt} img`, {
  "@media": { [standardMotion]: { transform: "scale(1.045)" } },
});
export const watchLabel = style({
  ...between,
  ...serif,
  width: "100%",
  color: "inherit",
  fontSize: `max(${t.type.lg},1.28cqw)`,
  padding: `${t.space.sm} ${t.space.md}`,
});
globalStyle(`${watchArt}:not(:empty) + ${watchLabel}`, {
  paddingLeft: "36%",
});
globalStyle(`${watchLabel} svg`, { flexShrink: 0, color: t.ink.secondary });
export const cardDialog = style({
  selectors: {
    ':root[data-shell="wide"] &': {
      width: "min(860px, 92vw)",
      // The native dialog already inherits the page's desktop scale.
      zoom: 1.14,
    },
    ':root[data-shell="compact"] &[data-presentation="drawer"]': {
      width: "100%",
      marginInline: "auto",
    },
  },
});
globalStyle(`${cardDialog} [data-dialog-body]`, { overflowY: "auto" });
globalStyle(`${cardDialog} [data-card-face]`, {
  width: "auto",
  maxWidth: "100%",
  height: "126%",
  cursor: "grab",
});
globalStyle(`:root[data-shell="compact"] ${cardDialog} [data-card-face]`, {
  height: "108%",
});
export const review = style({
  display: "flex",
  flexDirection: "column",
  marginBlock: "auto",
  paddingInline: t.space.sm,
  gap: t.space.lg,
  overflowY: "auto",
  color: t.ink.secondary,
  lineHeight: 1.6,
  fontSize: t.type.lg,
});
globalStyle(`${review} h3`, {
  margin: 0,
  fontSize: t.type.display,
});
globalStyle(`${review} p`, { margin: 0 });
export const priority = style({ ...between });
globalStyle(`${priority} :is(strong, time)`, {
  textTransform: "capitalize",
  color: t.ink.ivory,
});
const calendarInset = `max(${t.space.lg}, 1.55cqw)`;
export const seasonChange = style({
  ...surface,
  padding: calendarInset,
  selectors: { "& + &": { marginTop: t.space.lg } },
});
export const seasonHeading = style([
  dividerBottom,
  {
    display: "flex",
    alignItems: "center",
    gap: t.space.lg,
    paddingBottom: t.space.md,
    marginBottom: t.space.lg,
    fontSize: `max(${t.type.lg},1.28cqw)`,
    color: t.ink.primary,
  },
]);
export const quarter = style({
  fontSize: `max(${t.type.xl},1.72cqw)`,
  fontWeight: 600,
  color: t.ink.goldBright,
});
globalStyle(`${seasonHeading} time`, {
  lineHeight: 1.2,
});
export const transition = style({
  display: "grid",
  gridTemplateColumns: "repeat(2,minmax(0,1fr))",
  gap: t.space.md,
  "@media": { "screen and (max-width: 470px)": { gridTemplateColumns: "1fr" } },
});
export const change = style({
  selectors: {
    "& + &": {
      "@media": {
        "screen and (min-width:471px)": {
          paddingLeft: t.space.lg,
          background: `${dividerTokens.cutY} left center / 1px 100% no-repeat`,
        },
      },
    },
  },
});
export const staying = style({
  gridColumn: "1 / -1",
  paddingTop: t.space.sm,
});
globalStyle(`${transition} dt`, {
  display: "flex",
  alignItems: "center",
  gap: t.space.sm,
  fontSize: `max(${t.type.xl},1.84cqw)`,
  marginBottom: t.space.md,
});
globalStyle(`${staying} [role=separator]`, {
  flex: 1,
  marginLeft: t.space.sm,
  backgroundSize: "140% 100%",
  backgroundPosition: "right center",
});
globalStyle(`${transition} svg`, { color: t.ink.gold });
globalStyle(`${transition} dd`, {
  display: "grid",
  gap: t.space.sm,
  gridTemplateColumns: "minmax(0,1fr)",
  color: t.ink.secondary,
  fontSize: `max(${t.type.lg},1.19cqw)`,
  lineHeight: 1.4,
});
globalStyle(`${staying} dd`, {
  gridTemplateColumns: "repeat(3,minmax(0,1fr))",
  "@media": {
    "screen and (min-width:941px) and (max-width:1210px), screen and (max-width:660px)":
      { gridTemplateColumns: "repeat(2,minmax(0,1fr))" },
    "screen and (max-width: 460px)": { gridTemplateColumns: "1fr" },
  },
  gap: t.space.md,
  rowGap: t.space.lg,
});
globalStyle(`${transition} dd > span`, {
  justifyContent: "start",
  gap: t.space.md,
  lineHeight: "inherit",
});
globalStyle(`${transition} dd > span > span`, {
  whiteSpace: "normal",
});
globalStyle(`${transition} img`, {
  width: t.space.xl,
  height: t.space.xl,
  opacity: 1,
});
export const more = style({
  ...serif,
  display: "flex",
  gap: t.space.md,
  alignItems: "center",
  width: "100%",
  border: 0,
  background: "transparent",
  textAlign: "left",
  cursor: "pointer",
  fontSize: `max(${t.type.xl},1.65cqw)`,
  padding: `${t.space.lg} 0`,
  ":hover": { color: t.ink.goldBright },
  "@media": { [standardMotion]: { transition: `color ${feedbackTransition}` } },
});
globalStyle(`${more} [role=separator]`, { flex: 1 });
export const foldChevron = style({
  position: "relative",
  flex: "0 0 18px",
  height: "18px",
});
// Keep both strokes visible as they meet in a flat line halfway through the fold.
globalStyle(`${foldChevron}::before, ${foldChevron}::after`, {
  content: '""',
  position: "absolute",
  top: "calc(50% - 1px)",
  width: "50%",
  height: "2px",
  borderRadius: t.radius.pill,
  background: t.ink.primary,
  "@media": {
    [standardMotion]: { transition: `transform ${settleTransition}` },
  },
});
globalStyle(`${foldChevron}::before`, {
  left: "8%",
  transform: "rotate(45deg)",
});
globalStyle(`${foldChevron}::after`, {
  right: "8%",
  transform: "rotate(-45deg)",
});
globalStyle(`${more}[aria-expanded=true] ${foldChevron}::before`, {
  transform: "rotate(-45deg)",
});
globalStyle(`${more}[aria-expanded=true] ${foldChevron}::after`, {
  transform: "rotate(45deg)",
});
export const disclosure = style({
  display: "grid",
  gridTemplateRows: "1fr",
  opacity: 1,
  selectors: { "&[inert]": { gridTemplateRows: "0fr", opacity: 0 } },
  "@media": {
    [standardMotion]: {
      transition: `grid-template-rows ${settleTransition}, opacity ${settleTransition}`,
    },
  },
});
globalStyle(`${disclosure} > div`, { minHeight: 0, overflow: "hidden" });
globalStyle(`${disclosure} p:last-child`, { paddingBottom: t.space.md });
export const playBanner = style({
  ...surface,
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  alignItems: "start",
  gap: t.space.md,
  position: "relative",
  isolation: "isolate",
  overflow: "hidden",
  minHeight: "max(150px,12cqw)",
  padding: "max(22px,2cqw)",
  "::after": {
    content: '""',
    position: "absolute",
    inset: 0,
    zIndex: -1,
    background: `linear-gradient(90deg, ${t.ink.inverse}, ${t.glass.panel} 36%, transparent 88%)`,
  },
});
globalStyle(`${playBanner} img`, {
  position: "absolute",
  inset: 0,
  zIndex: -2,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  objectPosition: "50% 63%",
});
globalStyle(`${playBanner} h3`, {
  fontSize: `max(${t.type.display},2cqw)`,
  textShadow: `0 1px 5px ${t.ink.inverse}`,
});
export const schedule = style({
  ...surface,
  listStyle: "none",
  paddingInline: calendarInset,
});
globalStyle(`${content} ${schedule}`, { marginTop: t.space.md });
globalStyle(`p${schedule}`, { paddingBlock: t.space.lg });
export const event = style([
  dividerBottomUnlessLast,
  {
    ...between,
    ...serif,
    fontSize: `max(${t.type.lg},1.28cqw)`,
    padding: "max(13px,1.1cqw) 0",
    "@media": {
      [phone]: {
        flexDirection: "column",
        alignItems: "flex-start",
        gap: t.space.xs,
        fontSize: t.type.lg,
      },
    },
  },
]);
export const eventName = style({
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.sm,
  minWidth: 0,
});
export const eventDash = style({
  color: t.ink.secondary,
});
export const eventSets = style({
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.xs,
});
globalStyle(`${eventName} img`, {
  width: "1.18em",
  height: "1.18em",
  opacity: 0.92,
});
export const openNow = style({
  color: t.ink.goldBright,
  fontWeight: 600,
});
globalStyle(`${event} > :last-child`, {
  flexShrink: 0,
  fontFamily: t.font.face,
  fontSize: ".86em",
  color: t.ink.secondary,
  textAlign: "right",
  fontVariantNumeric: "tabular-nums",
  "@media": { [phone]: { textAlign: "left" } },
});
export const newsHeader = style({
  ...between,
  flexWrap: "wrap",
  marginBottom: t.space.lg,
});
globalStyle(`${newsHeader} h2`, { flex: "1 auto", paddingBottom: 0 });
export const textLink = style({
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.xs,
  color: t.ink.goldBright,
  fontFamily: t.font.face,
  fontSize: `max(${t.type.md},1.14cqw)`,
  fontWeight: 600,
  border: 0,
  background: "transparent",
  paddingBlock: t.space.xs,
  paddingInline: 0,
  cursor: "pointer",
  ":hover": {
    color: t.ink.ivoryHover,
    textDecoration: "underline",
    textUnderlineOffset: ".2em",
  },
});
globalStyle(`${content}[data-news=true]`, {
  gridTemplateRows: "minmax(0,1fr)",
  "@media": { [tablet]: { gridTemplateRows: "auto" } },
});
export const announcements = style({
  display: "grid",
  gridTemplateRows: "auto minmax(0,1fr) auto",
  gridTemplateColumns: "minmax(0,1fr)",
  "@media": { [tablet]: { gridTemplateRows: "auto" } },
});
export const news = style({
  display: "grid",
  gap: t.space.lg,
  alignContent: "start",
  gridAutoRows: "max-content",
  gridTemplateColumns: "minmax(0,1fr)",
  overflowY: "auto",
  ":focus-visible": { ...focus, outlineOffset: "-3px" },
  "@media": { [tablet]: { overflowY: "visible" } },
});
export const apiFooter = style({
  display: "grid",
  alignItems: "center",
  gridTemplateColumns: "1fr auto 1fr",
  gap: t.space.md,
  paddingTop: t.space.lg,
});
globalStyle(`${apiFooter} button`, { color: t.ink.primary, minHeight: 36 });

export const scheduled = style({
  ...surface,
  display: "grid",
  gap: t.space.md,
  alignItems: "start",
  marginTop: t.space.lg,
  padding: t.space.lg,
});
globalStyle(`${scheduled} h3 + p`, { marginTop: 0 });
export const announcement = style({
  ...surface,
  overflow: "hidden",
});
globalStyle(`${announcement} img`, {
  width: "100%",
  aspectRatio: "3.15",
  display: "block",
  objectPosition: "center 59%",
  borderRadius: 0,
  "@media": { [phone]: { aspectRatio: "2.35" } },
});
globalStyle(`${announcement} img[hidden]`, { display: "none" });
export const story = style({
  padding: "max(18px,1.5cqw) max(20px,1.9cqw) max(22px,1.9cqw)",
});
globalStyle(`${story} h3`, {
  fontSize: `max(${t.type.display},2.15cqw)`,
  textWrap: "balance",
  marginBlock: t.space.sm,
});
globalStyle(`${story} p`, {
  color: t.ink.primary,
  fontWeight: 400,
  fontSize: `max(${t.type.lg},1.18cqw)`,
});
