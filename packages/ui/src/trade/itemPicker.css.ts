import { globalStyle, style } from "@vanilla-extract/css";
import * as picker from "../inventory/picker.css";
import * as nav from "../navigation/navigation.css";
import * as controls from "../controls.css";
import { controlTokens as t } from "../controls.css";
import { feedbackTransition, standardMotion } from "../control-motion";

const serif = '"Lora", Georgia, serif';
const sans = t.font.face;
const shortLandscape = "(max-height: 480px) and (min-width: 659px)";

export const dialog = style({
  boxSizing: "border-box",
  width: "min(600px, 100vw)",
  height: "min(660px, 100dvh)",
  maxWidth: "100vw",
  maxHeight: "100dvh",
  padding: 0,
  margin: "auto",
  border: 0,
  background: "transparent",
  color: t.color.ink,
  "@media": {
    [shortLandscape]: { width: "min(680px, 100vw)" },
  },
  overflow: "auto",
  overscrollBehavior: "contain",
  selectors: {
    "&::backdrop": {
      background: "rgba(5, 8, 13, 0.62)",
      backdropFilter: "blur(6px)",
      overflow: "hidden",
      overscrollBehavior: "contain",
    },
  },
});

export const frame = style({
  height: "100%",
  minHeight: 290,
  boxSizing: "border-box",
  display: "grid",
  gridTemplateRows: "64px minmax(0, 1fr)",
  border: `1px solid ${t.color.edge}`,
  borderRadius: 16,
  padding: "0 20px",
  background: "rgba(12, 16, 24, 0.72)",
  backdropFilter: "blur(24px) saturate(170%)",
  WebkitBackdropFilter: "blur(24px) saturate(170%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 244, 214, 0.16), 0 24px 64px rgba(0, 0, 0, 0.6)",
  font: `400 14px/1.3 ${sans}`,
});

export const header = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  padding: "0 4px",
});

globalStyle(`${header} h2`, {
  margin: 0,
  outline: "none",
  font: `500 22px/1.15 ${serif}`,
  color: t.color.ink,
});

export const close = style({
  selectors: {
    "&&": {
      width: 34,
      minWidth: 0,
      height: 34,
      padding: 0,
      justifyContent: "center",
      borderRadius: 8,
      border: `1px solid transparent`,
      background: "transparent",
      boxShadow: "none",
      color: t.color.muted,
    },
    "&&:hover": {
      color: t.color.ink,
      borderColor: t.color.edge,
      background: "rgba(255, 244, 214, 0.06)",
    },
  },
});

globalStyle(`${frame} ${nav.tabRoot}`, {
  display: "grid",
  minHeight: 0,
  gridTemplateRows: "auto minmax(0, 1fr)",
  font: `500 14px/1.2 ${sans}`,
});

globalStyle(`${frame} ${nav.viewport}`, { marginInline: 0, paddingBottom: 0 });
globalStyle(`${frame} ${nav.strip}`, {
  gap: 8,
  border: 0,
  alignItems: "center",
});

globalStyle(`${frame} ${nav.trigger}`, {
  minWidth: 0,
  height: 36,
  padding: "0 14px",
  borderRadius: 9,
  border: `1px solid ${t.color.edge}`,
  color: t.color.muted,
  font: `500 13.5px/1 ${sans}`,
  background: "rgba(14, 19, 28, 0.5)",
});

globalStyle(`${frame} ${nav.trigger}[aria-selected=true]`, {
  color: t.color.gold,
  borderColor: t.color.gold,
  background: "rgba(215, 183, 124, 0.16)",
});

globalStyle(`${frame} ${nav.underline}`, { display: "none" });

globalStyle(`${frame} [role=tabpanel][data-state=active]`, {
  display: "grid",
  minHeight: 0,
  margin: 0,
  padding: "14px 0 0",
  gridTemplateRows: "auto minmax(0, 1fr) 48px",
  rowGap: 12,
});

export const search = style({ marginInline: 0 });

globalStyle(`${search} ${controls.frame}`, {
  height: 40,
  minHeight: 0,
  border: `1px solid ${t.color.edge}`,
  borderRadius: 10,
  paddingInline: 14,
  gap: 10,
  background: "rgba(10, 14, 20, 0.56)",
});

globalStyle(`${search} input`, { font: `400 14px/1.2 ${sans}` });

export const list = style({
  minHeight: 0,
  overflowY: "auto",
  overscrollBehaviorY: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(215, 183, 124, 0.45) transparent",
  alignSelf: "start",
  maxHeight: "100%",
  boxSizing: "border-box",
  border: `1px solid ${t.color.edge}`,
  borderRadius: 12,
  paddingBlock: 4,
  selectors: { "&[data-empty]": { alignSelf: "stretch", border: 0 } },
});

export const empty = style({
  selectors: { "&:empty": { height: 0, overflow: "hidden" } },
  height: "100%",
  display: "grid",
  placeItems: "center",
  padding: 0,
  margin: 0,
  font: `400 14px/1.4 ${sans}`,
  color: t.color.muted,
});

export const total = style({
  marginInline: 0,
  padding: "10px 4px 0",
  borderTop: "1px solid rgba(255, 244, 214, 0.12)",
  selectors: { "&:empty": { borderTop: 0 } },
  color: t.color.muted,
  font: `500 13.5px/1.25 ${sans}`,
});

globalStyle(`${frame} ${nav.trigger}`, {
  "@media": {
    [standardMotion]: {
      transition: `background-color ${feedbackTransition}, color ${feedbackTransition}, border-color ${feedbackTransition}`,
    },
  },
});

globalStyle(`${search} input::placeholder`, {
  color: t.color.hint,
  opacity: 1,
});
globalStyle(`${list} ${picker.picker}[data-mode=add]`, {
  border: 0,
  borderRadius: 0,
});
globalStyle(`${frame} [role=tabpanel]:has(${list}[data-kind=coin])`, {
  gridTemplateRows: "minmax(0, 1fr) 48px",
});
globalStyle(`${close}${close}`, {
  "@media": { "(pointer: coarse)": { width: "44PX", height: "44PX" } },
});
globalStyle(`${frame} ${nav.trigger}, ${search} ${controls.frame}`, {
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});
