import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import * as shelf from "./deck-shelf.css";

const { ink, glass, type, font } = t;
const screen = (size: string) => `calc(${size} / var(--sw-display-scale, 1))`;
const phone = "(max-width: 680px)";
const short = "(max-height: 540px)";
const row = { display: "flex", alignItems: "center", minWidth: 0 } as const;
const textShadow =
  "0 2px 6px " + ink.inverse + ", 0 5px 22px " + glass.elevated;
const bodySize = screen(type.sm);
const caption = {
  color: ink.secondary,
  fontSize: bodySize,
  "@media": { [phone]: { fontSize: screen(type.xs) } },
};

export const scene = style({
  position: "absolute",
  inset: 0,
  display: "grid",
  gridTemplateRows: "1fr auto 1fr",
  gridTemplateColumns: "minmax(0,1fr)",
  overflowY: "auto",
  overflowX: "hidden",
  isolation: "isolate",
  paddingInline:
    "max(4%, env(safe-area-inset-left)) max(4%,env(safe-area-inset-right))",
  color: ink.primary,
  fontFamily: font.face,
  fontWeight: 500,
  textShadow,
  background: `radial-gradient(ellipse 52% 39% at 50% 58%,${glass.control},transparent)`,
});
// The same shelf owns the queue controller across setup, search and cancel.
// Keep its scroll position but remove every background control from tab order.
globalStyle(shelf.page + ":has(> " + scene + ") > :not(" + scene + ")", {
  display: "none",
});
export const header = style({
  ...row,
  gap: "clamp(12PX,1.7vw,28PX)",
  alignSelf: "start",
  paddingTop: "max(clamp(20PX,3.5vh,48PX),env(safe-area-inset-top))",
  paddingBottom: "8PX",
  "@media": {
    [short]: {
      paddingTop: "max(5PX,env(safe-area-inset-top))",
      paddingBottom: 0,
    },
  },
});
const markHeight = "clamp(31PX,4vw,60PX)";
export const mark = style({
  width: "clamp(20PX,2.5vw,38PX)",
  height: markHeight,
});
export const markDivider = style({ height: markHeight, alignSelf: "center" });
export const terms = style({
  ...caption,
  display: "grid",
  gap: "3PX",
  flex: 1,
});
globalStyle(terms + " h1", {
  margin: 0,
  font: "500 " + screen(type.hero) + "/1.12 " + font.display,
  letterSpacing: "-.03em",
  color: ink.primary,
  "@media": {
    [phone]: { fontSize: screen(type.xl) },
    [short]: { fontSize: screen(type.lg) },
  },
});
export const center = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  textAlign: "center",
  alignSelf: "center",
  minWidth: 0,
});
export const crest = style({
  position: "relative",
  isolation: "isolate",
});
// This portrait has already appeared in the dialog. Keep its art visible
// while the seal moves, without repeating the initial portrait fade.
globalStyle(crest + " [data-art-ready]", { transition: "none" });
globalStyle(center + " [data-seal]", {
  width: "clamp(148PX,min(19vw,30dvh),290PX)",
  height: "auto",
  aspectRatio: "1",
  filter: "drop-shadow(0 7px 16px " + glass.panel + ")",
  "@media": {
    [phone]: { width: "clamp(140PX,23dvh,188PX)" },
    [short]: { width: "clamp(78PX,25dvh,125PX)" },
  },
});
export const title = style({
  margin: "clamp(12PX,2.6vh,32PX) 0 0",
  textWrap: "balance",
  letterSpacing: "-.035em",
  font:
    "500 clamp(" +
    screen(type.hero) +
    ",min(4vw,6.3dvh)," +
    screen("calc(" + type.hero + " * 2)") +
    ")/1.16 " +
    font.display,
  textShadow: "0 2px 7px " + ink.inverse + ", 0 5px 25px " + ink.inverse,
  outline: "none",
  "@media": {
    [phone]: {
      fontSize:
        "clamp(" + screen(type.display) + ",7.7vw," + screen(type.hero) + ")",
    },
    [short]: { fontSize: screen(type.display), marginTop: "4PX" },
  },
});
const sweep = keyframes({
  from: { backgroundPosition: "-50% 50%, right center, 0 50%" },
  "75%,100%": { backgroundPosition: "150% 50%, right center, 0 50%" },
});
export const time = style({
  ...row,
  justifyContent: "center",
  gap: ".4em",
  marginTop: "clamp(12PX,1.8vh,28PX)",
  color: ink.goldBright,
  fontSize: screen(type.xl),
  lineHeight: 1.25,
  "@media": { [short]: { fontSize: screen(type.lg), marginTop: "6PX" } },
});
globalStyle(time + "::before, " + time + "::after", {
  content: "",
  width: "clamp(56PX,10vw,160PX)",
  height: "6PX",
  background: `linear-gradient(90deg,transparent,${ink.goldBright},transparent) no-repeat 0 50%/34% 1PX, radial-gradient(circle,${ink.goldBright} 52%,transparent 60%) no-repeat right center/6PX 6PX,linear-gradient(90deg,transparent,${ink.gold}) no-repeat 0 50%/100% 1PX`,
  "@media": {
    [standardMotion]: { animation: `${sweep} 3.6s ease-in-out infinite` },
  },
});
globalStyle(time + "::after", { transform: "scaleX(-1)" });
globalStyle(scene + '[data-found="true"] ' + time, {
  gap: "1em",
  fontSize: screen(type.lg),
});
globalStyle(scene + '[data-found="true"] ' + title, { color: ink.goldBright });
// Albert Sans has proportional figures even when tabular-nums is requested.
export const digits = style({
  ...row,
  flex: "0 0 3.65em",
  justifyContent: "center",
  fontVariantNumeric: "tabular-nums",
});
globalStyle(digits + " span", { width: ".66em" });
globalStyle(digits + " span:nth-last-child(3)", { width: ".28em" });
export const estimate = style({
  ...caption,
  display: "grid",
  placeItems: "center",
  height: "clamp(34PX,5.4dvh,50PX)",
  "@media": {
    [phone]: { fontSize: screen(type.xs) },
    [short]: { height: "24PX", fontSize: screen(type.xs) },
  },
});
export const action = style({
  minHeight: "48PX",
  display: "grid",
  alignItems: "center",
});
globalStyle(scene + '[data-found="true"] ' + action, {
  marginTop: "clamp(34PX,5.4dvh,50PX)",
  "@media": { [short]: { marginTop: "24PX" } },
});
export const cancel = style({
  selectors: {
    "&&": {
      minWidth: "clamp(160PX,17vw,218PX)",
      minHeight: "46PX",
      fontSize: screen(type.md),
      borderRadius: t.radius.pill,
    },
  },
});
export const footer = style({
  ...row,
  alignSelf: "end",
  gap: "clamp(8PX,1.2vw,20PX)",
  paddingBottom: "max(clamp(30PX,6vh,74PX),env(safe-area-inset-bottom))",
  paddingTop: "10PX",
  "@media": {
    [short]: {
      paddingBottom: "max(10PX,env(safe-area-inset-bottom))",
      paddingTop: 0,
    },
  },
});
export const box = style({
  width: "clamp(76PX,9vw,132PX)",
  height: "clamp(76PX,9vw,132PX)",
  objectFit: "contain",
  margin:
    "clamp(-32PX,-2.1vw,-17PX) clamp(-22PX,-1.45vw,-12PX) clamp(-25PX,-1.7vw,-14PX) clamp(-26PX,-1.8vw,-15PX)",
  "@media": {
    [short]: {
      width: "62PX",
      height: "62PX",
      margin: "-14PX -10PX -12PX -12PX",
    },
  },
});
export const details = style({
  ...caption,
  display: "grid",
  gap: "4PX",
  minWidth: 0,
});
export const deck = style({
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  color: ink.primary,
  font: "500 " + screen(type.lg) + "/1.17 " + font.display,
  letterSpacing: "-.015em",
  "@media": { [phone]: { fontSize: screen(type.sm) } },
});
const drift = keyframes({
  from: { opacity: 0, transform: "translateY(34PX)" },
  "30%,65%": { opacity: 0.7 },
  to: { opacity: 0, transform: "translate(24PX,-76PX)" },
});
export const sparks = style({
  position: "absolute",
  inset: 0,
  pointerEvents: "none",
  overflow: "hidden",
  zIndex: -1,
  display: "none",
  "@media": { [standardMotion]: { display: "block" } },
});
globalStyle(sparks + " i", {
  position: "absolute",
  width: "2PX",
  height: "2PX",
  background: ink.goldBright,
  borderRadius: t.radius.pill,
  boxShadow: `0 0 6px ${ink.gold}`,
  animation: `${drift} 12s linear infinite`,
});
globalStyle(sparks + " i:nth-child(3n)", { width: "1PX", height: "1PX" });

const moving = scene + '[data-motion="true"]';
const searching = moving + '[data-found="false"]';
const matched = moving + '[data-found="true"]';
const arrive = cssEase(m.ease.arrive);
const rise = keyframes({
  from: { opacity: 0, transform: "translateY(12PX)" },
  to: { opacity: 1, transform: "none" },
});
globalStyle(moving + " " + header, {
  animation: `${rise} ${m.duration.scene}s ${arrive} backwards`,
});
globalStyle(moving + " " + details, {
  animation: `${rise} ${m.duration.scene}s ${arrive} ${m.duration.scene}s backwards`,
});
globalStyle(searching + " " + title, {
  animation: `${rise} ${m.duration.scene}s ${arrive} ${m.duration.marker}s backwards`,
});
globalStyle(searching + ` :is(${time}, ${estimate})`, {
  animation: `${rise} ${m.duration.scene}s ${arrive} ${m.duration.marker + m.stagger}s backwards`,
});
globalStyle(searching + " " + action, {
  animation: `${rise} ${m.duration.scene}s ${arrive}`,
});
const breathe = keyframes({
  "0%,100%": { opacity: 0.12, transform: "scale(.86)" },
  "50%": { opacity: 0.32, transform: "scale(1.04)" },
});
const ignite = keyframes({
  from: { opacity: 0.3, transform: "scale(.85)" },
  "35%": { opacity: 0.76 },
  to: { opacity: 0.28, transform: "scale(1.42)" },
});
globalStyle(moving + " " + crest + "::before", {
  content: "",
  position: "absolute",
  inset: "-30%",
  pointerEvents: "none",
  background: `radial-gradient(closest-side,${ink.goldBright},${ink.gold} 38%,transparent)`,
  animation: `${breathe} 4s ease-in-out ${m.duration.scene}s infinite backwards`,
});
globalStyle(matched + " " + crest + "::before", {
  animation: `${ignite} ${m.duration.hero}s ${arrive} both`,
});
const gleam = keyframes({
  from: { opacity: 0, transform: "scaleX(.2)" },
  "25%": { opacity: 1 },
  to: { opacity: 0, transform: "scaleX(1)" },
});
globalStyle(matched + " " + crest + "::after", {
  content: "",
  position: "absolute",
  zIndex: -1,
  inset: "42% auto",
  left: "50%",
  width: "min(300%, 96vw)",
  translate: "-50% 0",
  pointerEvents: "none",
  background: `radial-gradient(ellipse closest-side,${ink.goldBright},transparent) center/100% 2PX no-repeat, radial-gradient(ellipse closest-side,${ink.gold},transparent)`,
  animation: `${gleam} ${m.duration.hero}s ${arrive} both`,
});
