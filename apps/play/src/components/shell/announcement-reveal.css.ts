import { createVar, globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

// token-allow: theatrical washes, metallic highlights and print shadows belong to the artwork.
const narrow = "(max-width: 660px)";
const short = "(max-height: 510px)";
const desktop = "(min-width: 661px) and (min-height: 511px)";
const compactDesktop = `${desktop} and (max-height: 760px)`;
const accent = createVar();
const tint = createVar();
const copySpace = createVar();
const dateSpace = createVar();
export const delay = createVar();

export const dialog = style({
  selectors: {
    "&&": { border: 0, background: t.ink.inverse, boxShadow: t.shadow.modal },
    '&&[data-presentation="dialog"]': {
      width: "100%",
      maxWidth: "none",
      maxHeight: "100dvh",
      borderRadius: 0,
    },
    "&&::backdrop": { background: t.glass.panel },
  },
});
globalStyle(`${dialog} > [data-dialog-body]`, {
  padding: 0,
  overscrollBehavior: "contain",
  overflowY: "auto",
});
const settle = keyframes({
  from: { transform: "scale(1.09)", opacity: 0 },
  to: { transform: "none", opacity: 1 },
});
const lift = keyframes({
  from: {
    opacity: 0,
    transform: "perspective(850px) translateY(12%) rotateX(16deg) scale(.82)",
  },
  to: { opacity: 1, transform: "none" },
});
const strike = keyframes({
  "0%": { opacity: 0, scale: 1.65 },
  "70%": { opacity: 1, scale: 0.94 },
  "100%": { opacity: 1, scale: 1 },
});
const drifting = keyframes({
  from: { translate: "0 3%", opacity: 0 },
  to: { translate: "0 -3%", opacity: 1 },
});
export const stage = style({
  vars: { [tint]: "220,165,82" },
  isolation: "isolate",
  position: "relative",
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  alignItems: "center",
  textAlign: "center",
  boxSizing: "border-box",
  color: t.ink.primary,
  background: "#090c11",
  minHeight: "min(86dvh,1100px)",
  padding: "clamp(46px,5dvh,88px) 5vw",
  gap: "clamp(26px,4dvh,58px)",
  overflowWrap: "anywhere",
  textShadow: "0 2px 12px #000",
  selectors: {
    [`${dialog}[data-presentation=dialog] &, &[data-queued=true]`]: {
      height: "70dvh",
      minHeight: 0,
      padding: "clamp(35px,4dvh,54px) 0 clamp(20px,3dvh,36px)",
      gap: "clamp(12px,2dvh,28px)",
      "@media": {
        [desktop]: {
          padding: "clamp(24px,2.8dvh,54px) 0 clamp(20px,2.5dvh,36px)",
          gap: "clamp(12px,1.6dvh,28px)",
        },
        [compactDesktop]: { paddingBlock: "16px", gap: "8px" },
        [narrow]: {
          height: "min(88dvh,calc(100dvh - 60PX))",
          paddingBlock: "44px 22px",
        },
        [short]: { height: "calc(100dvh - 62PX)", paddingBlock: "14px" },
      },
    },
    '&[data-kind="supply_vote"]': { vars: { [tint]: "244,188,88" } },
    '&[data-kind="ban_update"]': { vars: { [tint]: "207,63,42" } },
    '&[data-kind="rotation"]': { vars: { [tint]: "76,173,199" } },
    '&[data-kind="format_update"]': { vars: { [tint]: "91,142,223" } },
  },
  "@media": {
    [narrow]: { minHeight: "78dvh", padding: "52px 4vw 38px", gap: "30px" },
    [short]: { paddingBlock: "32px", gap: "22px" },
  },
});
export const scene = style({
  position: "absolute",
  inset: 0,
  overflow: "hidden",
  zIndex: -1,
  pointerEvents: "none",
  background: `radial-gradient(ellipse at 50% 45%,rgba(${tint},.38),transparent 75%)`,
  "::after": {
    content: '""',
    position: "absolute",
    inset: 0,
    borderBlock: "1px solid transparent",
    borderImage:
      "linear-gradient(90deg,transparent,rgba(235,199,136,.62),transparent) 1",
  },
});
export const backdrop = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  objectPosition: "50% 36%",
  filter: "saturate(.84)",
  "@media": { [standardMotion]: { animation: `${settle} 1.6s ease-out` } },
});
export const light = style({
  position: "absolute",
  inset: 0,
  background: `linear-gradient(180deg,rgba(5,7,12,.88),rgba(5,7,12,.38) 40%,rgba(5,7,12,.68) 65%,#07090e 96%), radial-gradient(ellipse, rgba(${tint},.4),rgba(7,10,18,.42) 52%,rgba(7,10,18,.72))`,
  selectors: {
    [`${stage}[data-illustrated=true] &`]: {
      background:
        "linear-gradient(180deg, #06090f60, #080b13a8 44%,#07090ef2 87%),radial-gradient(ellipse,transparent 20%,#030509bf)",
    },
  },
});
export const sparks = style({
  position: "absolute",
  inset: "-6% 0",
  backgroundImage: Array.from(
    { length: 36 },
    (_, i) =>
      `radial-gradient(circle at ${(i * 73) % 101}% ${(i * i * 13 + 23) % 93}%,rgba(255,229,170,.${(i % 5) + 2}),rgba(${tint},.55) ${(i % 3) + 0.4}px,transparent ${(i % 4) + 3}px)`,
  ).join(","),
  "@media": { [standardMotion]: { animation: `${drifting} 4s ease-out both` } },
});
const enter = keyframes({
  from: { opacity: 0, transform: "translateX(min(5vw,72px))" },
  to: { opacity: 1, transform: "none" },
});
export const scroll = style({
  width: "100%",
  minHeight: 0,
  boxSizing: "border-box",
  selectors: {
    [`${dialog}[data-presentation=dialog] &, ${stage}[data-queued=true] &`]: {
      flex: "1 1 auto",
      display: "flex",
      flexDirection: "column",
      overflowY: "auto",
      overscrollBehavior: "contain",
      paddingInline: "5vw",
      scrollbarWidth: "thin",
      "@media": { [narrow]: { paddingInline: "4vw" } },
    },
  },
});
export const content = style({
  vars: { [copySpace]: "0px", [dateSpace]: "0px" },
  marginBlock: "auto",
  selectors: {
    [`${stage}[data-queued=true] &`]: {
      gap: "clamp(16px,2.6dvh,34px)",
      paddingBlock: "10px",
      "@media": {
        [standardMotion]: { animation: `${enter} .28s ease-out both` },
      },
    },
    [`${dialog}[data-presentation=dialog] &`]: {
      gap: "clamp(16px,2dvh,34px)",
      paddingBlock: "10px",
      "@media": { [compactDesktop]: { gap: "12px", paddingBlock: "6px" } },
    },
    "&:has(> p)": { vars: { [copySpace]: "86px" } },
    "&:has(> time)": { vars: { [dateSpace]: "40px" } },
  },
  width: "100%",
  display: "flex",
  alignItems: "center",
  flexDirection: "column",
  gap: "clamp(20px,3.25dvh,48px)",

  "@media": { [narrow]: { gap: "26px" }, [short]: { gap: "16px" } },
});
const smallType = {
  font: `700 ${t.type.sm}/1.4 ${t.font.face}`,
  letterSpacing: ".17em",
  textTransform: "uppercase" as const,
};
const rule = {
  content: '""',
  height: "1px",
  width: "min(12vw,172px)",
  background: "linear-gradient(90deg,transparent,currentColor)",
};
export const meta = style({
  ...smallType,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "18px",
  color: t.ink.goldBright,
  "::before": rule,
  "::after": { ...rule, transform: "rotate(180deg)" },
  "@media": {
    [narrow]: {
      fontSize: t.type.xs,
      letterSpacing: ".12em",
      gap: "10px",
      "::after": { width: "6vw" },
      "::before": { width: "6vw" },
    },
  },
});
globalStyle(`${meta} time`, {
  display: "flex",
  alignItems: "center",
  gap: "inherit",
  fontWeight: 500,
  letterSpacing: ".09em",
  color: t.ink.secondary,
});
globalStyle(`${meta} time::before`, {
  content: '""',
  background: t.ink.gold,
  width: "6px",
  height: "6px",
  transform: "rotate(45deg)",
});
export const title = style({
  margin: "14px auto 0",
  maxWidth: "26em",
  font: `500 clamp(${t.type.hero},min(4.1vw,7dvh),84px)/1.12 ${t.font.display}`,
  letterSpacing: "-.035em",
  textWrap: "balance",
  textShadow: "0 3px 20px #000",
  "@media": {
    [narrow]: { fontSize: "clamp(36px,7.5vw,52px)" },
    [short]: { fontSize: t.type.hero },
  },
});
export const summary = style({
  margin: 0,
  maxWidth: "54ch",
  whiteSpace: "pre-line",
  textWrap: "balance",
  color: t.ink.ivory,
  font: `500 ${t.type.xl}/1.55 ${t.font.face}`,
  "@media": { [narrow]: { fontSize: t.type.lg } },
});
export const effective = style({
  marginTop: "-10px",
  font: `600 ${t.type.lg}/1.4 ${t.font.face}`,
  color: t.ink.goldBright,
});
export const mark = style({
  width: "clamp(120px,15dvh,200px)",
  filter: "drop-shadow(0 0 40px rgba(238,159,57,.45))",
  "@media": { [standardMotion]: { animation: `${lift} .7s ease-out both` } },
});
export const footer = style({
  display: "grid",
  justifyItems: "center",
  gap: "16px",
  flexShrink: 0,
});
export const steps = style({ display: "flex", gap: "6px" });
globalStyle(`${steps} i`, {
  height: "3px",
  width: "min(5vw,34px)",
  borderRadius: t.radius.pill,
  background: t.glass.border,
});
globalStyle(`${steps} i[data-step=seen]`, {
  background: t.ink.gold,
  opacity: 0.54,
});
globalStyle(`${steps} i[data-step=current]`, {
  background: t.ink.goldBright,
  boxShadow: `0 0 10px ${t.ink.gold}`,
});
export const actions = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "16px",
  justifyContent: "center",
  textShadow: "none",
});
globalStyle(`${actions} button`, {
  minWidth: "184px",
  "@media": { [narrow]: { minWidth: "152px" } },
});

export const lineup = style({
  width: "100%",
  display: "flex",
  alignItems: "flex-start",
  justifyContent: "center",
  flexWrap: "wrap",
  gap: "clamp(24px,3vw,62px)",
  maxWidth: "min(1380px,158dvh)",
  "@media": { [narrow]: { gap: "24px 4vw" } },
});
const singleSize = "min(34vw,28dvh,345px)";
export const feature = style({
  vars: { [accent]: t.ink.gold },
  width: "min(55vw,27dvh,300px)",
});
export const figure = style({
  vars: { [accent]: t.status.warningInk },
  margin: 0,
  flexShrink: 0,
  width: "min(23%,29dvh,340px)",
  selectors: {
    [`${lineup}[data-count="1"] &`]: { width: singleSize },
    [`${lineup}[data-count="2"] &`]: { width: "min(38%,31dvh,358px)" },
    [`${lineup}[data-count="4"] &`]: { width: "min(21%,25dvh,310px)" },
    [`${lineup}[data-sets=true] &`]: { width: "min(29%,35dvh,430px)" },
    [`${lineup}[data-sets=true][data-count="4"] &`]: {
      width: "min(21%,33dvh,370px)",
    },
    '&[data-action="Banned"]': { vars: { [accent]: "#ff8876" } },
    '&[data-action="Now legal"], &[data-action="Added"], &[data-action="Off watchlist"]':
      { vars: { [accent]: t.status.liveInk } },
    '&[data-action="Removed"], &[data-action="Rotated out"]': {
      vars: { [accent]: "#f3ae98" },
    },
  },
  "@media": {
    [standardMotion]: {
      animation: `${lift} .54s cubic-bezier(.2,.8,.16,1) ${delay} both`,
    },
    [narrow]: {
      selectors: {
        "&&&&": { width: "42vw" },
        [`${lineup}[data-count="1"] &&&&`]: { width: "min(58vw,30dvh)" },
        [`${lineup}[data-count="3"] &&&&`]: { width: "28vw" },
      },
    },
  },
});
export const caption = style({
  display: "flex",
  flexDirection: "column",
  marginTop: "30px",
  gap: "6px",
  "@media": {
    [desktop]: {
      marginInline: "max(-1.25vw,-26px)",
      selectors: { [`${lineup}[data-count="1"] &`]: { marginInline: "-12vw" } },
    },
    [narrow]: { marginTop: "20px", gap: "4px" },
    [compactDesktop]: { marginTop: "22px", gap: "4px" },
  },
});
export const status = style({
  ...smallType,
  color: accent,
  "@media": { [narrow]: { fontSize: t.type.xs, letterSpacing: ".07em" } },
});
export const name = style({
  font: `500 ${t.type.display}/1.18 ${t.font.display}`,
  textWrap: "balance",
  "@media": { [narrow]: { fontSize: t.type.lg } },
});
export const card = style({
  position: "relative",
  aspectRatio: "488 / 680",
  borderRadius: "5% / 3.6%",
  background: `linear-gradient(145deg,#262938,#090c11)`,
  boxShadow: `0 20px 46px #000d,0 0 50px color-mix(in srgb, ${accent} 24%,transparent), inset 0 0 0 1px #fce6be55`,
  "::after": {
    content: '""',
    position: "absolute",
    inset: 0,
    borderRadius: "inherit",
    boxShadow: "inset 0 1px 2px #ffffff78, inset 0 -1px 1px #ffffff30",
    background: "linear-gradient(130deg,rgba(255,255,255,.1),transparent 28%)",
  },
});
export const fallback = style({
  position: "absolute",
  width: "36%",
  inset: "50% auto auto 50%",
  translate: "-50% -50%",
});
export const face = style({
  position: "absolute",
  inset: 0,
  display: "block",
  width: "100%",
  height: "100%",
  borderRadius: "inherit",
  selectors: {
    [`${figure}[data-action="Banned"] &`]: {
      filter: "brightness(.78) saturate(.65)",
    },
  },
});
const impact = {
  [standardMotion]: {
    animation: `${strike} .32s cubic-bezier(.25,.7,.1,1) calc(${delay} + .44s) both`,
  },
};
const enamel =
  "linear-gradient(148deg,#ffb294 2%,#ff422d 26%,#bc130e 57%,#f8331e 82%,#ff8c70)";
export const ban = style({
  position: "absolute",
  zIndex: 1,
  width: "58%",
  aspectRatio: "1",
  top: "51%",
  left: "50%",
  translate: "-50% -50%",
  filter:
    "drop-shadow(0 3px 1px #440501) drop-shadow(0 6px 8px #170202bf) drop-shadow(0 0 12px #ff281984)",
  transform: "rotate(-9deg)",
  "::before": {
    content: '""',
    position: "absolute",
    inset: 0,
    background: enamel,
    borderRadius: "50%",
    maskImage: "radial-gradient(closest-side,transparent 77%,black 79%)",
    boxShadow: "inset 0 2px 2px #ffd3af",
  },
  "::after": {
    content: '""',
    position: "absolute",
    width: "88%",
    height: "11%",
    left: "6%",
    top: "44.5%",
    background: enamel,
    transform: "rotate(45deg)",
    boxShadow: "inset 0 1px 1px #ffb69e",
  },
  "@media": impact,
});
export const seal = style({
  position: "absolute",
  zIndex: 1,
  bottom: "-5%",
  left: "50%",
  translate: "-50% 0",
  width: "25%",
  aspectRatio: "1",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  color: accent,
  background: `radial-gradient(circle at 50% 0,color-mix(in srgb,${accent} 25%,#090b12),#090b12 80%)`,
  border: "2px solid currentColor",
  boxShadow: `0 4px 14px #000,0 0 24px color-mix(in srgb,${accent} 55%,transparent)`,
  "@media": impact,
});
globalStyle(`${seal} svg`, { width: "57%", height: "57%" });
export const set = style({
  aspectRatio: "1 / 1.13",
  position: "relative",
  overflow: "hidden",
  borderRadius: "50% 50% 3% 3% / 42% 42% 3% 3%",
  background: `linear-gradient(145deg, color-mix(in srgb, ${accent} 46%,#0c121b),#070a0d)`,
  boxShadow: `0 0 50px color-mix(in srgb,${accent} 18%,transparent),0 14px 40px #030406b3`,
  "::after": {
    content: '""',
    position: "absolute",
    inset: 0,
    borderRadius: "inherit",
    boxShadow: `inset 0 2px 1px ${accent},inset 0 0 0 1px #ffefc061`,
    background:
      "linear-gradient(transparent 32%,rgba(6,9,16,.4) 55%,#070a10 100%)",
  },
  "@media": {
    [narrow]: {
      aspectRatio: "1 / 1.52",
      selectors: {
        [`${lineup}[data-count="4"] &`]: { aspectRatio: "1 / 1.16" },
      },
    },
  },
});
export const landscape = style({
  width: "100%",
  height: "100%",
  objectFit: "cover",
  selectors: {
    [`${figure}[data-action="Rotated out"] &`]: {
      filter: "saturate(.48) brightness(.9)",
    },
  },
});
export const symbol = style({
  position: "absolute",
  inset: "46% 26% 8%",
  zIndex: 1,
  filter: "drop-shadow(0 2px 3px #000) drop-shadow(0 0 15px #030409c9)",
});
export const glyph = style({
  width: "100%",
  height: "100%",
  objectFit: "contain",
  filter:
    "brightness(0) invert(.94) sepia(.8) saturate(1.8) hue-rotate(333deg)",
  selectors: {
    [`${figure}[data-action="Rotated out"] &`]: {
      filter: "brightness(0) invert(.91)",
    },
  },
});
export const brackets = style({
  display: "flex",
  justifyContent: "center",
  position: "relative",
  alignItems: "stretch",
  font: `500 ${t.type.xl}/1.45 ${t.font.face}`,
  textWrap: "balance",
  color: t.ink.ivory,
  "::after": {
    content: '""',
    position: "absolute",
    width: "1px",
    height: "100%",
    background: "linear-gradient(transparent,#f4d399,transparent)",
  },
  "@media": { [narrow]: { fontSize: t.type.lg } },
});
globalStyle(`${brackets} section`, {
  width: "min(43vw,430px)",
  boxSizing: "border-box",
  padding: "24px min(3vw,40px)",
});
globalStyle(`${brackets} strong`, {
  display: "block",
  font: `500 clamp(${t.type.display},3.5vw,64px)/1.2 ${t.font.display}`,
  marginBottom: "18px",
  color: t.ink.goldBright,
});

// Leave room for the title, captions and controls, plus optional copy and dates.
const artHeight = `clamp(19dvh, 50dvh - 186px - ${copySpace} - ${dateSpace}, 36dvh)`;
globalStyle(
  `${dialog}[data-presentation=dialog] ${lineup}[data-sets=true] ${figure}`,
  {
    "@media": { [desktop]: { maxWidth: `calc(${artHeight} / 1.13)` } },
  },
);
globalStyle(
  `${dialog}[data-presentation=dialog] ${lineup}[data-sets=false] ${figure}`,
  {
    "@media": { [desktop]: { maxWidth: `calc(${artHeight} * 488 / 680)` } },
  },
);
export const picks = style({
  display: "flex",
  justifyContent: "center",
  alignItems: "start",
  gap: "clamp(12px,3vw,66px)",
  marginBlock: "min(2vh,30px)",
  "@media": {
    [`${desktop} and (max-height: 820px)`]: {
      marginBlock: 0,
    },
  },
});
export const pick = style({
  width: "min(23vw,28dvh,300px)",
  display: "grid",
  justifyItems: "center",
  gap: "26px",
  color: t.ink.ivory,
  "@media": {
    [standardMotion]: { animation: `${lift} .54s ease-out ${delay} both` },
    [narrow]: { width: "28vw", gap: "18px" },
    [compactDesktop]: { width: "23dvh", gap: "16px" },
  },
});
export const quota = style({
  display: "grid",
  placeItems: "center",
  width: "68%",
  aspectRatio: "1",
  position: "relative",
  isolation: "isolate",
  font: `500 clamp(${t.type.hero},min(6vw,10dvh),116px)/1 ${t.font.display}`,
  color: t.ink.goldBright,
  textShadow: "0 0 30px #ffce7290,0 2px 3px #09070a",
  marginBlock: "12%",
  "::before": {
    content: '""',
    position: "absolute",
    inset: "3%",
    transform: "rotate(45deg)",
    zIndex: -1,
    border: "1px solid currentColor",
    background:
      "linear-gradient(135deg,#ad834c,#1b191b 23%,#101823 67%,#966230)",
    boxShadow:
      "0 0 52px #f1ac4340, 0 14px 44px #05070993,inset 0 0 14px #fac05c55",
  },
  "::after": {
    content: '""',
    position: "absolute",
    inset: "8%",
    transform: "rotate(45deg)",
    zIndex: -1,
    border: "1px solid #edd29277",
    background: "radial-gradient(ellipse,#57463288,#0b1019b0)",
  },
});
