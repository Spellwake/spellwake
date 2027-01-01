import { createVar, globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  dividerTop,
  splitStageTokens as stageTokens,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

// token-allow: metallic highlights and print shadows belong to the artwork.
const narrow = "(max-width: 600px)";
/** A phone on its side. Two panes still fit across, but the height runs out. */
const short = "(min-width: 601px) and (max-height: 470px)";
const mix = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

/** What changed: a ban, a return, a rotation. */
const accent = createVar();
/** The light in the chamber, from the kind of announcement. */
const glow = createVar();
export const delay = createVar();

const lift = keyframes({
  from: { opacity: 0, transform: "translateY(14px) scale(.94)" },
  to: { opacity: 1, transform: "none" },
});
const strike = keyframes({
  "0%": { opacity: 0, scale: 1.65 },
  "70%": { opacity: 1, scale: 0.94 },
  "100%": { opacity: 1, scale: 1 },
});
const enter = keyframes({
  from: { opacity: 0, transform: "translateX(18px)" },
  to: { opacity: 1, transform: "none" },
});

/** The Play dialog's two tones: what changed in the dark chamber, what it means beside it. */
export const dialog = style({
  selectors: {
    "&&": {
      background: stageTokens.shellBg,
      borderColor: stageTokens.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    '&&[data-presentation="dialog"]': {
      width: "min(1180px, 92vw)",
      borderRadius: stageTokens.shellRadius,
      boxShadow: stageTokens.shellShadow,
    },
    // The handle sits on the chamber and the safe area on the copy.
    '&&[data-presentation="drawer"]': {
      background: `linear-gradient(${stageTokens.showcaseBg} 50%, ${stageTokens.controlsBg} 50%)`,
    },
    // Stepping through several updates never moves the button under the thumb.
    '&&[data-presentation="drawer"]:has([data-queued="true"])': {
      height: "min(88dvh, calc(100dvh - 60PX))",
    },
  },
  "@media": {
    [short]: {
      selectors: {
        '&&&[data-presentation="drawer"]': {
          height: "calc(100dvh - 20PX)",
          maxHeight: "calc(100dvh - 20PX)",
          background: `linear-gradient(90deg, ${stageTokens.showcaseBg} 50%, ${stageTokens.controlsBg} 50%)`,
        },
      },
    },
  },
});
globalStyle(`${dialog} > [data-dialog-body]`, {
  display: "flex",
  flexDirection: "column",
  padding: 0,
  overflow: "hidden",
  overscrollBehavior: "contain",
  "@media": { [narrow]: { display: "block", overflowY: "auto" } },
});

export const stage = style({
  vars: { [glow]: t.ink.gold },
  flex: "1 1 auto",
  display: "grid",
  gridTemplateColumns: "minmax(0, 1.14fr) minmax(0, 1fr)",
  gridTemplateRows: "minmax(0, 1fr)",
  height: "min(760px, calc(100dvh - 48px))",
  minHeight: 0,
  overflowWrap: "anywhere",
  selectors: {
    '&[data-kind="ban_update"]': { vars: { [glow]: t.status.dangerInk } },
    '&[data-kind="rotation"], &[data-kind="format_update"]': {
      vars: { [glow]: t.status.infoInk },
    },
  },
  "@media": {
    [narrow]: {
      display: "flex",
      flexDirection: "column",
      height: "auto",
      minHeight: "100%",
    },
    [short]: {
      gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)",
      height: "100%",
    },
  },
});

/** The dark side, closed by a tapered slit toward the copy. */
export const chamber = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  minWidth: 0,
  minHeight: 0,
  overflow: "hidden",
  background: stageTokens.showcaseFallbackBg,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      zIndex: 1,
      inset: 0,
      background: `radial-gradient(ellipse 62% 54% at 50% 46%, ${mix(glow, 17)}, ${mix(glow, 5)} 54%, transparent)`,
      pointerEvents: "none",
    },
    // The artwork rises out of the handle's strip instead of starting under it.
    [`${dialog}[data-presentation="drawer"] &::before`]: {
      background: `linear-gradient(${stageTokens.showcaseBg}, transparent 34%), radial-gradient(ellipse 62% 54% at 50% 46%, ${mix(glow, 17)}, ${mix(glow, 5)} 54%, transparent)`,
    },
    "&::after": {
      content: '""',
      position: "absolute",
      zIndex: 4,
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": {
    [narrow]: {
      flexShrink: 0,
      selectors: {
        "&::after": {
          top: "auto",
          bottom: 0,
          left: "4px",
          right: "4px",
          width: "auto",
          height: "1px",
          background: dividerTokens.cutX,
        },
      },
    },
  },
});
/** With no cards to show, the artwork itself is the subject. */
export const art = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  objectPosition: "50% 36%",
  maskImage: "linear-gradient(#000 46%, rgba(0, 0, 0, .18))",
  opacity: 0.82,
});
export const subject = style({
  position: "relative",
  zIndex: 2,
  flex: 1,
  display: "flex",
  minWidth: 0,
  minHeight: 0,
  boxSizing: "border-box",
  padding: "36px 32px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  "@media": {
    [narrow]: {
      minHeight: "280px",
      padding: "22px 24px 26px",
      overflowY: "visible",
    },
    [short]: { padding: "14px 20px 20px" },
  },
});
globalStyle(`${subject} > *`, { margin: "auto" });

/** The lighter side: the headline, what it means, and the way on. */
export const pane = style({
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
  minHeight: 0,
  background: stageTokens.controlsBg,
  "@media": { [narrow]: { flex: "1 0 auto" } },
});
export const copy = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  minHeight: 0,
  // Clear of the close button that floats in this corner.
  marginTop: "54px",
  padding: "0 36px 26px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  // Long copy dissolves into its own bottom margin rather than being cut off.
  maskImage: "linear-gradient(#000 calc(100% - 26px), transparent)",
  "@media": {
    [narrow]: {
      maskImage: "none",
      marginTop: 0,
      padding: "24px 24px 22px",
      overflowY: "visible",
    },
    [short]: { marginTop: "16px", padding: "0 28px 14px" },
  },
});
export const content = style({
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  marginBlock: "auto",
  selectors: {
    [`${stage}[data-queued=true] &`]: {
      "@media": {
        [standardMotion]: { animation: `${enter} .28s ease-out both` },
      },
    },
  },
  "@media": {
    [narrow]: { gap: "16px", marginBlock: "0 auto" },
    [short]: { gap: "12px" },
  },
});
export const title = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.hero}/1.16 ${t.font.display}`,
  letterSpacing: "-0.015em",
  textWrap: "balance",
  "@media": {
    [narrow]: { fontSize: t.type.display },
    // The heading reaches the close button's corner here.
    [short]: { fontSize: t.type.xl, paddingInlineEnd: "44PX" },
  },
});
export const meta = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "2px 8px",
  margin: "10px 0 0",
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.4 ${t.font.face}`,
  "@media": { [short]: { marginTop: "5px" } },
});
export const kind = style({ color: t.ink.gold });
export const summary = style({
  margin: 0,
  whiteSpace: "pre-line",
  color: t.ink.secondary,
  font: `400 ${t.type.md}/1.58 ${t.font.face}`,
  textWrap: "pretty",
  "@media": { [short]: { lineHeight: 1.48 } },
});
export const effective = style({
  color: t.ink.goldBright,
  font: `600 ${t.type.sm}/1.4 ${t.font.face}`,
});

export const footer = style([
  dividerTop,
  {
    flexShrink: 0,
    display: "flex",
    flexDirection: "column",
    gap: "16px",
    padding: "22px 36px 28px",
    background: stageTokens.controlsBg,
    "@media": {
      [narrow]: {
        position: "sticky",
        zIndex: 3,
        bottom: 0,
        gap: "14px",
        padding: "16px 24px 20px",
      },
      [short]: { gap: "10px", padding: "12px 28px 16px" },
    },
  },
]);
export const action = style({ width: "100%" });
export const steps = style({ display: "flex", gap: "6px" });
globalStyle(`${steps} i`, {
  flex: 1,
  height: "3px",
  borderRadius: t.radius.pill,
  background: t.glass.border,
});
globalStyle(`${steps} i[data-step=seen]`, {
  background: t.ink.gold,
  opacity: 0.5,
});
globalStyle(`${steps} i[data-step=current]`, { background: t.ink.goldBright });

/** Up to four cards fill the chamber; a longer list scrolls in threes. */
export const lineup = style({
  width: "100%",
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-start",
  justifyContent: "center",
  gap: "26px 24px",
  selectors: {
    // Two over two, never three and a straggler.
    '&[data-count="4"]': { maxWidth: "460px" },
  },
  "@media": {
    [narrow]: { gap: "20px 18px" },
    [short]: { selectors: { '&[data-count="4"]': { maxWidth: "none" } } },
  },
});
// On a phone a long list becomes one row to swipe along, not a wall to scroll past.
const row = {
  justifyContent: "flex-start",
  flexWrap: "nowrap",
  overflowX: "auto",
  scrollSnapType: "x proximity",
  scrollbarWidth: "none",
  // Room for the seals and shadows that overhang a card.
  paddingBlock: "8px 4px",
} as const;
globalStyle(`${subject} > ${lineup}[data-count="5"]`, {
  "@media": { [narrow]: row, [short]: row },
});
globalStyle(
  `${subject} > ${lineup}:is([data-count="3"], [data-count="4"])`,
  { "@media": { [short]: row } },
);
export const feature = style({
  vars: { [accent]: t.ink.gold },
  width: "min(74%, 330px)",
  "@media": {
    [narrow]: { width: "min(48%, 24dvh)" },
    [short]: { width: "min(60%, 42dvh)" },
  },
});
export const figure = style({
  vars: { [accent]: t.status.warningInk },
  flexShrink: 0,
  width: "min(29%, 170px)",
  margin: 0,
  textAlign: "center",
  scrollSnapAlign: "start",
  selectors: {
    [`${lineup}[data-count="1"] &`]: { width: "min(66%, 318px)" },
    [`${lineup}[data-count="2"] &`]: { width: "min(46%, 250px)" },
    [`${lineup}[data-count="3"] &`]: { width: "min(29%, 200px)" },
    [`${lineup}[data-count="4"] &`]: { width: "min(44%, 164px)" },
    [`${lineup}[data-sets=true][data-count="4"] &`]: {
      width: "min(46%, 206px)",
    },
    '&[data-action="Banned"], &[data-action="Removed"], &[data-action="Rotated out"]':
      { vars: { [accent]: t.status.dangerInk } },
    '&[data-action="Now legal"], &[data-action="Added"], &[data-action="Off watchlist"], &[data-action="Rotated in"]':
      { vars: { [accent]: t.status.liveInk } },
  },
  "@media": {
    [standardMotion]: {
      animation: `${lift} .44s cubic-bezier(.2,.8,.16,1) ${delay} both`,
    },
    [narrow]: {
      selectors: {
        // Two and a half to a screen, so the row shows that it carries on.
        "&&&&": { width: "36%" },
        [`${lineup}[data-count="1"] &&&&`]: { width: "min(46%, 24dvh)" },
        [`${lineup}[data-count="2"] &&&&`]: { width: "min(43%, 23dvh)" },
        [`${lineup}[data-count="3"] &&&&`]: { width: "29%" },
        [`${lineup}[data-count="4"] &&&&`]: { width: "min(34%, 15dvh)" },
      },
    },
    [short]: {
      selectors: {
        "&&&&": { width: "27dvh" },
        [`${lineup}[data-count="1"] &&&&`]: { width: "40dvh" },
        [`${lineup}[data-count="2"] &&&&`]: { width: "min(44%, 36dvh)" },
      },
    },
  },
});
export const caption = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  // Clear of the seal that hangs over the card's foot.
  marginTop: "24px",
  "@media": {
    [narrow]: { gap: "2px", marginTop: "18px" },
    [short]: { gap: "2px", marginTop: "16px" },
  },
});
export const name = style({
  color: t.ink.primary,
  font: `500 ${t.type.md}/1.22 ${t.font.display}`,
  textWrap: "balance",
  selectors: {
    [`${lineup}:is([data-count="1"], [data-count="2"]) &`]: {
      fontSize: t.type.lg,
    },
  },
});
export const status = style({
  color: accent,
  font: `600 ${t.type.xs}/1.3 ${t.font.face}`,
});

export const card = style({
  position: "relative",
  aspectRatio: "488 / 680",
  borderRadius: "5% / 3.6%",
  background: `linear-gradient(145deg, #262938, ${stageTokens.showcaseBg})`,
  boxShadow: `${t.shadow.card}, 0 0 38px ${mix(accent, 14)}, inset 0 0 0 1px ${t.glass.border}`,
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
    animation: `${strike} .32s cubic-bezier(.25,.7,.1,1) calc(${delay} + .34s) both`,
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
  filter: "drop-shadow(0 3px 1px #440501) drop-shadow(0 6px 8px #170202bf)",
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
  width: "24%",
  aspectRatio: "1",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  color: accent,
  background: `radial-gradient(circle at 50% 0, color-mix(in srgb, ${accent} 22%, ${stageTokens.showcaseBg}), ${stageTokens.showcaseBg} 80%)`,
  border: "1.5px solid currentColor",
  boxShadow: t.shadow.card,
  "@media": impact,
});
globalStyle(`${seal} svg`, { width: "57%", height: "57%" });

/** A set is its artwork under an arch, with its symbol set into the foot. */
export const set = style({
  aspectRatio: "1 / 1.13",
  position: "relative",
  overflow: "hidden",
  borderRadius: "50% 50% 4% 4% / 42% 42% 4% 4%",
  background: `linear-gradient(145deg, color-mix(in srgb, ${accent} 24%, ${stageTokens.showcaseBg}), ${stageTokens.showcaseBg})`,
  boxShadow: t.shadow.card,
  "::after": {
    content: '""',
    position: "absolute",
    inset: 0,
    borderRadius: "inherit",
    boxShadow: `inset 0 1.5px 1px ${mix(accent, 70)}, inset 0 0 0 1px ${t.glass.border}`,
    background:
      "linear-gradient(transparent 32%,rgba(6,9,16,.4) 55%,#070a10 100%)",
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
  inset: "48% 28% 10%",
  zIndex: 1,
  filter: "drop-shadow(0 2px 3px #000)",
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
  width: "100%",
  maxWidth: "400px",
  textAlign: "center",
  color: t.ink.secondary,
  font: `400 ${t.type.md}/1.5 ${t.font.face}`,
  textWrap: "balance",
});
globalStyle(`${brackets} section`, {
  padding: "30px 0",
  "@media": {
    [narrow]: { padding: "18px 0" },
    [short]: { padding: "12px 0" },
  },
});
export const bracketCut = style([dividerBottom]);
globalStyle(`${brackets} strong`, {
  display: "block",
  marginBottom: "10px",
  color: t.ink.goldBright,
  font: `500 ${t.type.hero}/1.2 ${t.font.display}`,
  "@media": {
    [narrow]: { fontSize: t.type.display },
    [short]: { marginBottom: "4px", fontSize: t.type.xl },
  },
});

export const picks = style({
  width: "100%",
  display: "flex",
  justifyContent: "center",
  alignItems: "flex-start",
  gap: "20px",
});
export const pick = style({
  flex: "0 1 156px",
  display: "grid",
  justifyItems: "center",
  gap: "20px",
  minWidth: 0,
  textAlign: "center",
  "@media": {
    [standardMotion]: {
      animation: `${lift} .44s cubic-bezier(.2,.8,.16,1) ${delay} both`,
    },
    [narrow]: { gap: "12px" },
    [short]: { gap: "10px" },
  },
});
/** How many picks a player has, cut like the navigation's own diamond. */
export const quota = style({
  display: "grid",
  placeItems: "center",
  position: "relative",
  isolation: "isolate",
  width: "62%",
  aspectRatio: "1",
  marginBlock: "12%",
  color: t.ink.goldBright,
  font: `500 ${t.type.hero}/1 ${t.font.display}`,
  "::before": {
    content: '""',
    position: "absolute",
    zIndex: -1,
    inset: "3%",
    transform: "rotate(45deg)",
    border: `1px solid ${mix(t.ink.gold, 62)}`,
    borderRadius: t.radius.sm,
    background: `linear-gradient(135deg, ${mix(t.ink.gold, 26)}, ${stageTokens.showcaseBg} 58%)`,
    boxShadow: t.shadow.card,
  },
});
