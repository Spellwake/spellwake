import {
  navigationGlass,
  glassEdge,
  solid,
} from "../../components/shell/glass.css";
import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  dividerRight,
  dividerTop,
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
      width: "min(70%,260px)",
    },
  },
});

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
    [tablet]: { padding: "26px 4% 50px", "::after": { display: "none" } },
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
globalStyle(`${backdrop} [data-ready]`, { zIndex: 1 });
export const painting = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  objectPosition: "center top",
  "@media": {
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
globalStyle(`${caption} > :is(h1, p, div)`, { position: "relative" });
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
globalStyle(`${caption}[data-compact=true] > p`, {
  "@media": { [tablet]: { display: "none" } },
});
export const name = style({
  ...serif,
  letterSpacing: "-.01em",
  fontSize: "5.02cqw",
  fontWeight: 600,
  "@media": { [tablet]: { fontSize: "clamp(48px,10cqw,84px)" } },
});
globalStyle(`${caption} p`, {
  fontSize: "1.99cqw",
  fontStyle: "italic",
  fontWeight: 400,
  lineHeight: 1.33,
  maxWidth: "31cqw",
  textWrap: "balance",
  paddingBlock: "0.7cqw 1.4cqw",
  "@media": {
    [tablet]: {
      fontSize: t.type.xl,
      maxWidth: "25ch",
      paddingBlock: "8px 20px",
    },
  },
});
export const calendar = style({
  fontSize: "max(19px,1.46cqw)",
  fontWeight: 400,
  lineHeight: 1.4,
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
});
export const season = style({ letterSpacing: ".055em", wordSpacing: ".12em" });
globalStyle(`${caption}[data-compact=true] ${calendar}`, {
  "@media": { [tablet]: { fontSize: t.type.lg, marginTop: t.space.sm } },
});
export const fallback = style({
  font: `500 ${t.type.md}/1.5 ${t.font.face}`,
  color: t.ink.ivory,
});
export const next = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  gap: "1.8cqw",
  border: 0,
  padding: "1.45cqw 0",
  marginTop: "1.5cqw",
  font: "inherit",
  color: t.ink.ivory,
  textShadow: "inherit",
  background: "transparent",
  cursor: "pointer",
  "::before": {
    content: '""',
    position: "absolute",
    inset: "0 15% auto 0",
    height: "1px",
    background: dividerTokens.cutX,
  },
  ":hover": { color: t.ink.goldBright },
  "@media": {
    [tablet]: { marginTop: "14px", paddingBlock: "12px", gap: t.space.md },
  },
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
export const heading = style({
  ...serif,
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
  marginTop: ".25em",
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
export const legend = style({
  font: `500 ${t.type.md}/1.4 ${t.font.face}`,
  color: t.ink.secondary,
  textAlign: "right",
  letterSpacing: ".025em",
});
export const columns = style({
  display: "grid",
  gridTemplateColumns: "minmax(0,1fr)",
});
export const surface = {
  border: `1px solid ${t.glass.border}`,
  borderRadius: t.radius.lg,
  background: `color-mix(in srgb, ${t.glass.control} 70%, transparent)`,
} as const;
export const ruling = style({
  ...surface,
  isolation: "isolate",
  position: "relative",
  overflow: "hidden",
  display: "flex",
  alignItems: "center",
  gap: "max(24px,2cqw)",
  padding: "max(16px,1.35cqw)",
  color: t.ink.primary,
  selectors: { "& + &": { marginTop: t.space.lg } },
  "@media": { [phone]: { flexDirection: "column", gap: t.space.md } },
});
globalStyle(`${ruling} > div`, { flex: 1, width: "100%" });
globalStyle(`${ruling} img:last-of-type`, {
  width: "clamp(105px,9.3cqw,184px)",
  "@media": { [phone]: { width: "42%" } },
});
globalStyle(`${ruling} h3`, {
  ...serif,
  fontSize: `max(${t.type.display},2.13cqw)`,
});
export const thumbnail = style({
  width: "max(70px,5cqw)",
  aspectRatio: "1.5",
  objectFit: "cover",
  borderRadius: t.radius.sm,
});
globalStyle(`${ruling} ${thumbnail}`, {
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  opacity: 0.46,
  maskImage: "linear-gradient(90deg,black,transparent 80%)",
  zIndex: -1,
  "@media": {
    [phone]: { maskImage: "linear-gradient(black,transparent 75%)" },
  },
});
export const face = style({
  width: "min(45%,290px)",
  borderRadius: t.radius.lg,
  boxShadow: t.shadow.card,
  "@media": { [phone]: { width: "65%", margin: "auto" } },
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
globalStyle(`${content} p`, { maxWidth: "70ch", lineHeight: 1.62 });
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
globalStyle(`${watch} img`, {
  width: "39%",
  height: "100%",
  position: "absolute",
  inset: 0,
  objectPosition: "50% 28%",
  maskImage: "linear-gradient(90deg,black 53%,transparent)",
  zIndex: -1,
  "@media": {
    "(prefers-reduced-motion: no-preference)": {
      transition: "transform 240ms ease-out",
    },
  },
});
globalStyle(`${watch}:is(:hover,:focus-visible) img`, {
  transform: "scale(1.045)",
});
export const watchLabel = style({
  ...between,
  ...serif,
  width: "100%",
  color: "inherit",
  fontSize: `max(${t.type.lg},1.28cqw)`,
  padding: `${t.space.sm} ${t.space.md}`,
});
globalStyle(`${watch} img:not([hidden]) + ${watchLabel}`, {
  paddingLeft: "36%",
});
globalStyle(`${watchLabel} svg`, { flexShrink: 0, color: t.ink.secondary });
export const review = style({
  display: "flex",
  alignItems: "center",
  gap: t.space.xl,
  color: t.ink.secondary,
  lineHeight: 1.6,
  "@media": { [phone]: { flexDirection: "column", gap: t.space.md } },
});
globalStyle(`${review} h3`, {
  margin: `${t.space.xs} 0 ${t.space.md}`,
  fontSize: t.type.display,
});
globalStyle(`${review} p`, { margin: `0 0 ${t.space.lg}` });
export const priority = style({
  display: "flex",
  gap: t.space.md,
  paddingTop: t.space.md,
});
globalStyle(`${priority} strong`, {
  textTransform: "capitalize",
  color: t.ink.ivory,
});
export const details = style([dividerTop, { marginTop: t.space.sm }]);
globalStyle(`${details} summary::-webkit-details-marker`, { display: "none" });
globalStyle(`${details}[open] summary > svg`, { transform: "rotate(180deg)" });
globalStyle(`${details} > p:last-child`, { paddingBottom: t.space.lg });
export const seasonChange = style({
  selectors: { "& + &": { marginTop: t.space.xl } },
});
export const seasonHeading = style({
  display: "flex",
  alignItems: "center",
  gap: t.space.lg,
  paddingBlock: `${t.space.xs} ${t.space.lg}`,
  fontSize: `max(${t.type.lg},1.28cqw)`,
  color: t.ink.primary,
});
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
  paddingBlock: t.space.md,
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

  paddingBlock: "max(20px,1.6cqw)",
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
  color: t.ink.primary,
});
globalStyle(`${transition} dd > span > span`, {
  whiteSpace: "normal",
  lineHeight: 1.4,
  fontSize: `max(${t.type.lg},1.19cqw)`,
  fontWeight: 400,
});
globalStyle(`${transition} img`, {
  width: t.space.xl,
  height: t.space.xl,
  opacity: 1,
});
export const more = style({
  ...between,
  cursor: "pointer",
  listStyle: "none",
  color: t.ink.primary,
  paddingBlock: t.space.lg,
  ":hover": { color: t.ink.goldBright },
});
globalStyle(`${more} svg`, { color: t.ink.gold, flexShrink: 0 });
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
  listStyle: "none",
  padding: 0,
});
globalStyle(`${content} ${schedule}`, { marginTop: t.space.sm });
export const event = style([
  dividerBottomUnlessLast,
  {
    ...between,
    ...serif,
    fontSize: `max(${t.type.xl},1.55cqw)`,
    padding: "max(14px,1.26cqw) 0",
    "@media": { [phone]: { fontSize: t.type.lg } },
  },
]);
globalStyle(`${event} > :last-child`, {
  fontFamily: t.font.face,
  fontSize: ".91em",
  color: t.ink.primary,
  textAlign: "right",
  fontVariantNumeric: "tabular-nums",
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
