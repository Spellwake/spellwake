import { createVar, globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import * as search from "../collection/ranked-search.css";

const { ink, glass, font, type } = t;
const screen = (size: string) => `calc(${size} / var(--sw-display-scale, 1))`;
const phone = "(max-width: 770px)";
const short = "(max-height: 630px)";
const compact = "(max-height: 470px)";
const tiny = "(max-height: 335px)";
const size = createVar();
const ellipsis = {
  overflow: "hidden",
  whiteSpace: "nowrap",
  textOverflow: "ellipsis",
} as const;

export const stage = style({
  position: "fixed",
  inset: 0,
  zIndex: 120,
  isolation: "isolate",
  overflow: "hidden",
  color: ink.primary,
  fontFamily: font.face,
  fontWeight: 500,
  textShadow: `0 2px 6px ${ink.inverse}, 0 5px 22px ${glass.elevated}`,
  background: ink.inverse,
  selectors: {
    '&[data-motion="true"]': { transition: "opacity 280ms ease-out" },
    '&[data-ready="true"]': { opacity: 0, pointerEvents: "none" },
  },
  "::after": {
    content: "",
    position: "absolute",
    inset: 0,
    zIndex: -1,
    background: `radial-gradient(ellipse 52% 60% at center, ${glass.panel}, transparent), color-mix(in srgb, ${ink.inverse} 12%, transparent)`,
  },
});
const moving = stage + '[data-motion="true"]';
globalStyle(stage + '[data-motion="false"] ' + search.sparks, {
  display: "none",
});
globalStyle(stage + " " + search.header, {
  position: "absolute",
  insetInline:
    "max(4%,env(safe-area-inset-left)) max(4%,env(safe-area-inset-right))",
  "@media": { [short]: { paddingTop: "max(2dvh,env(safe-area-inset-top))" } },
});
globalStyle(stage + " " + search.terms, {
  minWidth: 0,
  gridTemplateColumns: "minmax(0, 1fr)",
});
globalStyle(stage + " " + search.terms + " h1", {
  ...ellipsis,
  lineHeight: 1.18,
  fontSize: `clamp(${screen(type.xl)}, min(2.42vw,4.45dvh), ${screen(type.hero)})`,
  "@media": {
    [phone]: {
      fontSize: `clamp(${screen(type.lg)},5.4vw,${screen(type.display)})`,
    },
    [short]: { fontSize: screen(type.lg) },
  },
});
globalStyle(stage + " " + search.terms + " span", {
  ...ellipsis,
  "@media": { [compact]: { display: "none" } },
});
globalStyle(stage + " " + search.footer, {
  position: "absolute",
  bottom: 0,
  left: "max(4%,env(safe-area-inset-left))",
  maxWidth: "42%",
  "@media": {
    [phone]: {
      maxWidth: "88%",
      paddingBottom: "max(4.8dvh,env(safe-area-inset-bottom))",
    },
    [short]: {
      maxWidth: "32%",
      paddingBottom: "max(3dvh,env(safe-area-inset-bottom))",
    },
    [compact]: { display: "none" },
  },
});
globalStyle(stage + " " + search.box, { flexShrink: 0 });
globalStyle(stage + ' [data-box-still="loading"]', { visibility: "hidden" });

export const table = style({
  position: "absolute",
  inset: "11.2dvh 4vw",
  display: "grid",
  gridTemplateRows: "1fr auto 1fr",
  gridTemplateColumns: "minmax(0,1fr)",
  justifyItems: "center",
  gap: "clamp(10PX,4.75dvh,58PX)",
  vars: { [size]: "min(16vw,21.6dvh,224PX)" },
  selectors: {
    [stage + '[data-count="2"] &']: {
      vars: { [size]: "min(24vw,22.3dvh,244PX)" },
    },
  },
  "@media": {
    [phone]: {
      inset: "12dvh 2vw",
      gap: "5.9dvh",
      vars: { [size]: "min(31vw,21dvh)" },
      selectors: {
        [stage + '[data-count="2"] &']: { vars: { [size]: "min(44vw,23dvh)" } },
      },
    },
    [short]: { insetBlock: "14dvh 10dvh", gap: "3.9dvh" },
    [compact]: { insetBlock: "14dvh 6dvh", gap: "3dvh" },
    [tiny]: { insetBlock: "13dvh 4dvh", gap: "1.8dvh" },
  },
});
export const row = style({
  display: "flex",
  justifyContent: "center",
  width: "min(80vw,108dvh,1200PX)",
  ":first-child": { alignSelf: "end" },
  ":last-child": { alignSelf: "start", paddingTop: "1.9dvh" },
  "@media": {
    [phone]: { width: "96vw" },
    [compact]: {
      width: "min(88vw,164dvh)",
      ":last-child": { paddingTop: ".65dvh" },
    },
  },
});
export const seat = style({
  width: "33.33%",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  selectors: {
    [stage + '[data-count="2"] &']: { width: "90%" },
    [stage + '[data-count="4"] &']: { width: "41.34%" },
    [stage + ':is([data-count="3"],[data-count="5"]) &']: { width: "36.66%" },
  },
  "@media": {
    [compact]: { vars: { [size]: "19dvh" } },
    [tiny]: { vars: { [size]: "16dvh" } },
  },
});
export const portrait = style({
  display: "flex",
  width: size,
  height: size,
  margin: `calc(-.113 * ${size}) 0 calc(-.065 * ${size})`,
  filter: `drop-shadow(0 6px 11px ${glass.panel})`,
});
globalStyle(portrait + " [data-seal]", { width: size, height: size });
export const name = style({
  ...ellipsis,
  font: `500 clamp(${screen(type.md)},min(1.7vw,2.94dvh),${screen(type.display)})/1.2 ${font.display}`,
  letterSpacing: "-.02em",
  padding: "1PX 4PX",
  maxWidth: "95%",
  selectors: { [seat + '[data-viewer="true"] &']: { color: ink.goldBright } },
  "@media": {
    [phone]: { fontSize: `clamp(${screen(type.sm)},4.3vw,${screen(type.xl)})` },
    [short]: { fontSize: screen(type.sm) },
    [tiny]: { fontSize: screen(type.xs) },
  },
});

export const title = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  margin: 0,
  gap: "clamp(18PX,1.9vw,32PX)",
  whiteSpace: "nowrap",
  font: `500 clamp(${screen(type.hero)},min(4.05vw,6.15dvh),${screen("calc(" + type.hero + " * 2)")})/1.16 ${font.display}`,
  letterSpacing: "-.037em",
  textShadow: `0 2px 7px ${ink.inverse}, 0 6px 24px ${ink.inverse}`,
  "@media": {
    [phone]: {
      gap: "3.45vw",
      fontSize: `min(7.8vw,${screen("calc(" + type.hero + " * 1.2)")})`,
    },
    [short]: { fontSize: `min(7.8vw,5.75dvh,${screen(type.hero)})` },
    [compact]: { fontSize: screen(type.xl) },
    [tiny]: { fontSize: screen(type.lg) },
  },
});
globalStyle(title + "::before, " + title + "::after", {
  content: "",
  width: "clamp(88PX,11vw,186PX)",
  height: "8PX",
  background: `radial-gradient(circle,${ink.goldBright} 49%,transparent 63%) right center/8PX 8PX no-repeat,linear-gradient(90deg,transparent,${ink.gold}) left center/100% 1PX no-repeat`,
  "@media": {
    [phone]: { width: "min(14vw,104PX)", backgroundSize: "6PX 6PX,100% 1PX" },
  },
});
globalStyle(title + "::after", { transform: "scaleX(-1)" });

export const status = style({
  display: "grid",
  placeItems: "center",
  height: "1.38em",
  marginTop: "clamp(4PX,.75dvh,9PX)",
  fontSize: `clamp(${screen(type.xs)},min(1.2vw,1.94dvh),${screen(type.md)})`,
  lineHeight: 1.2,
  color: ink.secondary,
  "@media": {
    [short]: { fontSize: screen(type.xs), height: "15PX", marginTop: "3PX" },
    [compact]: { marginTop: "1PX" },
  },
});
const complete = status + '[data-complete="true"]';
export const track = style({
  gridArea: "1 / 1",
  height: "3PX",
  width: "clamp(78PX,8.3vw,122PX)",
  borderRadius: t.radius.pill,
  overflow: "hidden",
  background: `color-mix(in srgb, ${ink.secondary} 25%, transparent)`,
  boxShadow: `0 1px 5px ${glass.recessed}`,
  selectors: {
    [moving + " &"]: {
      transition:
        "transform 172ms ease-in-out 42ms, opacity 111ms ease-in-out 100ms",
    },
    [complete + " &"]: {
      transform: "translateX(-1.36em) scaleX(.07)",
      opacity: 0,
    },
  },
  "@media": { [phone]: { width: "min(21vw,82PX)" } },
});
export const fill = style({
  display: "block",
  height: "100%",
  background: `linear-gradient(90deg,${ink.gold},${ink.goldBright})`,
  transformOrigin: "left",
  selectors: { [moving + " &"]: { transition: "transform 120ms ease-out" } },
});
const waiting = keyframes({
  from: { transform: "translateX(-100%)" },
  to: { transform: "translateX(300%)" },
});
export const pending = style({
  display: "block",
  width: "34%",
  height: "100%",
  background: `linear-gradient(90deg,transparent,${ink.gold},transparent)`,
  selectors: {
    [moving + " &"]: { animation: `${waiting} 1.45s ease-in-out infinite` },
  },
});
export const check = style({
  gridArea: "1 / 1",
  display: "flex",
  alignItems: "center",
  gap: "5PX",
});
globalStyle(check + " svg", {
  width: "1.08em",
  height: "1.08em",
  color: t.status.successInk,
  clipPath: "inset(0 100% 0 0)",
});
globalStyle(check + " span", { opacity: 0, transform: "translateY(3PX)" });
globalStyle(moving + " " + check + " svg", {
  transition: "clip-path 249ms ease-out 144ms",
});
globalStyle(moving + " " + check + " span", {
  transition: "opacity 244ms ease-out 181ms, transform 244ms ease-out 181ms",
});
globalStyle(complete + " " + check + " svg", { clipPath: "inset(0)" });
globalStyle(complete + " " + check + " span", {
  opacity: 1,
  transform: "none",
});
