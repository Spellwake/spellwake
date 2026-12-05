import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { feedbackTransition, standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";

const phone = ':root[data-device="phone"] &';
const compact = ':root[data-shell="compact"] &';
const wide = ':root:not([data-shell="compact"]) &';

/** Option A: Celestial Brass Astrolabe Medallions along the Collection shelf. */
export const strip = style({
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "12px",
  position: "relative",
  selectors: {
    '&[data-place="edge"]': {
      position: "absolute",
      left: "50%",
      bottom: 0,
      transform: "translateX(-50%)",
      zIndex: 3,
      width: "max-content",
      maxWidth: "calc(100% - 32px)",
      padding: "24px 40px 26px",
      pointerEvents: "none",
    },
    '&[data-place="edge"]::before': {
      content: '""',
      position: "absolute",
      inset: "-18px -36px 0 -36px",
      zIndex: -1,
      pointerEvents: "none",
      backdropFilter: "blur(16px) saturate(1.06)",
      WebkitBackdropFilter: "blur(16px) saturate(1.06)",
      WebkitMaskImage:
        "radial-gradient(64% 88% at 50% 62%, #000 46%, rgba(0, 0, 0, 0.6) 68%, transparent 100%)",
      maskImage:
        "radial-gradient(64% 88% at 50% 62%, #000 46%, rgba(0, 0, 0, 0.6) 68%, transparent 100%)",
    },
    [`${compact}[data-place="edge"]`]: { display: "none" },
    '&[data-place="list"]': { margin: "8px 0 150px" },
    [`${wide}[data-place="list"]`]: { display: "none" },
    [phone]: { alignItems: "stretch" },
  },
});

export const header = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  width: "100%",
  maxWidth: "560px",
  marginBottom: "6px",
});

export const headerRule = style({
  flex: "1 1 48px",
  height: "1px",
  background:
    "linear-gradient(90deg, transparent 0%, rgba(215, 183, 124, 0.34) 50%, transparent 100%)",
});

export const heading = style({
  fontFamily: t.font.display,
  fontSize: "12.5px",
  fontWeight: 500,
  letterSpacing: "0.24em",
  textTransform: "uppercase",
  color: "rgba(238, 219, 178, 0.86)",
  whiteSpace: "nowrap",
});

export const railWrap = style({
  position: "relative",
  width: "100%",
  display: "flex",
  justifyContent: "center",
  alignItems: "center",
});

export const list = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "center",
  gap: "20px",
  margin: 0,
  padding: "6px 8px 20px",
  listStyle: "none",
  pointerEvents: "auto",
  selectors: {
    [phone]: {
      flexWrap: "nowrap",
      justifyContent: "flex-start",
      overflowX: "auto",
      scrollSnapType: "x mandatory",
      scrollbarWidth: "none",
      marginInline: "-16px",
      paddingInline: "16px",
      gap: "16px",
    },
  },
});

export const medallion = style({
  position: "relative",
  flexShrink: 0,
  selectors: {
    '&[aria-busy="true"]:not([data-phoenix])': { opacity: 0.55 },
    [phone]: { scrollSnapAlign: "start" },
  },
});

export const dial = style({
  position: "relative",
  boxSizing: "border-box",
  width: "156px",
  height: "156px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  background:
    "radial-gradient(circle at 50% 24%, rgba(30, 38, 56, 0.95) 0%, rgba(13, 17, 27, 0.97) 68%, rgba(8, 10, 16, 0.99) 100%)",
  border: "1.5px solid rgba(215, 183, 124, 0.48)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 245, 220, 0.14), inset 0 0 0 4px rgba(10, 13, 20, 0.82), inset 0 0 0 5px rgba(215, 183, 124, 0.18), 0 16px 34px rgba(0, 0, 0, 0.56)",
  color: t.color.ink,
  selectors: {
    [`${medallion}[data-tier="high"] &`]: {
      borderWidth: "2px",
      borderColor: "rgba(236, 198, 122, 0.78)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 248, 228, 0.22), inset 0 0 0 4px rgba(14, 15, 20, 0.86), inset 0 0 0 5.5px rgba(232, 194, 118, 0.34), 0 16px 36px rgba(0, 0, 0, 0.62), 0 0 22px rgba(232, 194, 118, 0.16)",
    },
    [`${medallion}[data-done="true"] &`]: {
      borderColor: "rgba(248, 214, 138, 0.92)",
      background:
        "radial-gradient(circle at 50% 30%, rgba(66, 50, 24, 0.94) 0%, rgba(26, 22, 16, 0.96) 72%, rgba(14, 13, 12, 0.98) 100%)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 248, 228, 0.28), inset 0 0 0 4px rgba(22, 18, 12, 0.84), inset 0 0 24px rgba(242, 200, 112, 0.26), 0 14px 32px rgba(0, 0, 0, 0.54), 0 0 28px rgba(242, 200, 112, 0.26)",
    },
    [`${medallion}[data-phoenix="burning"] &`]: {
      borderColor: "rgba(244, 132, 48, 0.88)",
      boxShadow:
        "inset 0 0 26px rgba(224, 86, 24, 0.34), 0 12px 30px rgba(0, 0, 0, 0.65), 0 0 24px rgba(242, 118, 36, 0.36)",
    },
    [`${medallion}[data-phoenix="rebirth"] &`]: {
      borderColor: "rgba(255, 228, 152, 0.95)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 250, 230, 0.36), inset 0 0 28px rgba(248, 204, 112, 0.34), 0 14px 34px rgba(0, 0, 0, 0.58), 0 0 32px rgba(248, 204, 112, 0.42)",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `border-color ${feedbackTransition}, box-shadow ${feedbackTransition}`,
    },
  },
});

export const ringSvg = style({
  position: "absolute",
  inset: "3px",
  width: "calc(100% - 6px)",
  height: "calc(100% - 6px)",
  transform: "rotate(-90deg)",
  overflow: "visible",
  pointerEvents: "none",
});

export const ringTrack = style({
  stroke: "rgba(255, 244, 214, 0.1)",
  strokeWidth: 4,
});

export const ringFill = style({
  strokeWidth: 4.5,
  strokeLinecap: "round",
  filter: "drop-shadow(0 0 6px rgba(238, 198, 116, 0.55))",
});

export const face = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "flex-start",
  textAlign: "center",
  gap: "3px",
  padding: "22px 16px 22px",
  width: "100%",
  height: "100%",
  boxSizing: "border-box",
});

export const crest = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "5px",
  height: "24px",
  flexShrink: 0,
});

export const manaPip = style({
  width: "22px",
  height: "22px",
  borderRadius: "50%",
  boxShadow: "0 1px 4px rgba(0, 0, 0, 0.65)",
});

export const crestGlyph = style({
  width: "22px",
  height: "22px",
  color: "#d9bc82",
  strokeWidth: 1.7,
  transform: "translateY(-1px)",
});

export const dialValue = style({
  display: "inline-flex",
  alignItems: "baseline",
  justifyContent: "center",
  gap: "2px",
  fontFamily: t.font.display,
  fontVariantNumeric: "lining-nums tabular-nums",
  lineHeight: 1.05,
  color: "#f6efe1",
  selectors: {
    [`${medallion}[data-done="true"] &`]: {
      color: "#fae5b2",
    },
  },
});

export const dialNum = style({
  fontSize: "23px",
  fontWeight: 600,
  color: "#fff5dc",
});

export const dialSlash = style({
  fontSize: "14px",
  fontWeight: 400,
  color: "rgba(244, 218, 152, 0.55)",
});

export const dialTarget = style({
  fontSize: "15px",
  fontWeight: 500,
  color: "#c2b69f",
});

export const check = style({
  width: "26px",
  height: "26px",
  strokeWidth: 2.6,
  color: "#fbe4a8",
  filter: "drop-shadow(0 0 8px rgba(244, 218, 152, 0.7))",
});

export const text = style({
  fontFamily: t.font.face,
  fontSize: "11.5px",
  fontWeight: 500,
  lineHeight: 1.24,
  minHeight: "2.48em",
  color: "#ede4d3",
  maxWidth: "112px",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
});

export const coinSeal = style({
  position: "absolute",
  bottom: "-12px",
  left: "50%",
  transform: "translateX(-50%)",
  zIndex: 4,
  minWidth: "42px",
  height: "26px",
  padding: "0 8px",
  borderRadius: "999px",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  fontFamily: t.font.display,
  fontSize: "13px",
  fontWeight: 700,
  fontVariantNumeric: "lining-nums tabular-nums",
  color: "#1b1409",
  background:
    "linear-gradient(180deg, #f7df9d 0%, #d4a652 58%, #a6782e 100%)",
  border: "1.5px solid #fff0c4",
  boxShadow:
    "0 4px 12px rgba(0, 0, 0, 0.65), inset 0 1px 0 rgba(255, 255, 255, 0.45)",
  selectors: {
    [`${medallion}[data-tier="high"] &`]: {
      borderColor: "#fff6d8",
      boxShadow:
        "0 4px 14px rgba(0, 0, 0, 0.72), 0 0 10px rgba(244, 206, 120, 0.38), inset 0 1px 0 rgba(255, 255, 255, 0.55)",
    },
  },
});

export const swap = style({
  appearance: "none",
  position: "absolute",
  top: "4px",
  right: "4px",
  zIndex: 5,
  display: "grid",
  placeItems: "center",
  width: "28px",
  height: "28px",
  padding: 0,
  borderRadius: "50%",
  border: "1.5px solid rgba(232, 194, 118, 0.55)",
  background: "linear-gradient(180deg, #1d2230 0%, #10131c 100%)",
  color: "#e9d29f",
  boxShadow: "0 4px 10px rgba(0, 0, 0, 0.6)",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      color: "#fff5d8",
      borderColor: "#f7de9c",
      background: "linear-gradient(180deg, #2d2618 0%, #18140d 100%)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    "&:disabled": { cursor: "default", opacity: 0.45 },
  },
  "@media": {
    [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET },
    [standardMotion]: {
      transition: `color ${feedbackTransition}, border-color ${feedbackTransition}, background-color ${feedbackTransition}, transform 240ms cubic-bezier(0.22, 1, 0.36, 1)`,
      selectors: {
        "&:hover:not(:disabled)": { transform: "rotate(90deg)" },
      },
    },
  },
});
globalStyle(`${swap} > svg`, {
  width: "13px",
  height: "13px",
  strokeWidth: 2,
});

export const notice = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: "13.5px",
  lineHeight: 1.25,
  color: t.color.gold,
  textAlign: "center",
});
