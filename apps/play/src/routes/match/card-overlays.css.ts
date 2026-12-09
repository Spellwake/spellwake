import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const brass = "#d7b77c";
const teal = "#5ec7c4";
const smokedGlass = "rgba(12, 16, 23, 0.88)";

/* Direct Up-In-Your-Face Card Inspection (S1-07 Rev 2) ------------------- */

export const inspectBackdrop = style({
  position: "fixed",
  inset: 0,
  zIndex: 40,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  padding: "24px",
  background: "rgba(6, 8, 12, 0.62)",
  backdropFilter: "blur(6px)",
});

export const inspectCardFrame = style({
  position: "relative",
  width: "min(480px, 84vw, 72vh)",
  aspectRatio: "63 / 88",
  borderRadius: "14px",
  boxShadow:
    "0 28px 64px rgba(0, 0, 0, 0.78), 0 0 0 1px rgba(215, 183, 124, 0.36)",
  overflow: "hidden",
  background: "#12161f",
  flexShrink: 0,
});

export const inspectCardImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  userSelect: "none",
  pointerEvents: "none",
});

export const inspectFallbackFace = style({
  position: "absolute",
  inset: 0,
  display: "flex",
  flexDirection: "column",
  padding: "18px",
  gap: "10px",
  background: "linear-gradient(160deg, #1b202b, #0e121a)",
  color: "#eee7db",
  fontFamily: shellTokens.serif,
});

export const inspectFallbackHeader = style({
  display: "flex",
  justifyContent: "space-between",
  alignItems: "baseline",
  gap: "8px",
  paddingBottom: "8px",
  borderBottom: "1px solid rgba(215, 183, 124, 0.3)",
  fontSize: "20px",
  fontWeight: 600,
});

export const inspectFallbackType = style({
  fontSize: "14px",
  color: brass,
  letterSpacing: "0.02em",
});

export const inspectFallbackRules = style({
  flex: 1,
  margin: 0,
  fontSize: "15px",
  lineHeight: 1.45,
  color: "#e6dfd2",
  whiteSpace: "pre-wrap",
  overflowY: "auto",
});

/** Interactive ability overlay anchored directly inside the printed rules-text box on the card face. */
export const onCardAbilityLayer = style({
  position: "absolute",
  left: "6.5%",
  right: "6.5%",
  top: "62%",
  bottom: "8.5%",
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "6px",
  pointerEvents: "auto",
});

export const onCardAbilityBand = style({
  appearance: "none",
  width: "100%",
  textAlign: "left",
  padding: "8px 10px",
  borderRadius: "6px",
  border: `1.5px solid ${brass}`,
  background: "rgba(12, 16, 23, 0.78)",
  backdropFilter: "blur(6px)",
  boxShadow: "0 0 14px rgba(215, 183, 124, 0.28)",
  color: "#fff4d8",
  font: `500 13px/1.3 "Plus Jakarta Sans", system-ui, -apple-system, sans-serif`,
  cursor: "pointer",
  transition: "border-color 140ms ease, background 140ms ease, box-shadow 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: teal,
      background: "rgba(16, 24, 34, 0.9)",
      boxShadow: "0 0 16px rgba(94, 199, 196, 0.38)",
    },
    "&:disabled": {
      opacity: 0.55,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const onCardAbilityTag = style({
  display: "inline-block",
  marginRight: "6px",
  padding: "1px 5px",
  borderRadius: "4px",
  background: "rgba(215, 183, 124, 0.22)",
  border: "1px solid rgba(215, 183, 124, 0.45)",
  color: brass,
  fontSize: "10px",
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  verticalAlign: "middle",
});

export const inspectBottomBar = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
});

export const inspectPillButton = style({
  appearance: "none",
  padding: "9px 18px",
  borderRadius: "7px",
  border: `1px solid ${brass}`,
  background:
    "linear-gradient(180deg, rgba(169, 138, 89, 0.34), rgba(12, 16, 23, 0.9))",
  backdropFilter: "blur(12px)",
  color: "#eee7db",
  font: `500 16px/1.15 ${shellTokens.serif}`,
  cursor: "pointer",
  boxShadow: "0 8px 22px rgba(0, 0, 0, 0.45)",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "#f0d7a0",
      background:
        "linear-gradient(180deg, rgba(196, 162, 108, 0.44), rgba(16, 20, 28, 0.92))",
    },
    "&:disabled": { opacity: 0.55, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const inspectHint = style({
  margin: 0,
  font: `400 13px/1.2 "Plus Jakarta Sans", system-ui, -apple-system, sans-serif`,
  color: "#bdb5a7",
  textShadow: "0 1px 4px rgba(0, 0, 0, 0.9)",
});

/* Universal Folded-Fan Stack Browser (S1-06 Rev 2) ----------------------- */

export const fanBackdrop = style({
  position: "fixed",
  inset: 0,
  zIndex: 35,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "18px",
  padding: "68px 24px 28px",
  overscrollBehavior: "contain",
  outline: "none",
  userSelect: "none",
  background: "rgba(6, 8, 12, 0.54)",
  backdropFilter: "blur(5px)",
});

export const fanStage = style({
  position: "relative",
  width: "min(1240px, 94vw)",
  height: "min(410px, 54vh)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  perspective: "1200px",
  overflow: "visible",
  pointerEvents: "none",
});

export const fanCardButton = style({
  appearance: "none",
  position: "absolute",
  left: "50%",
  top: "50%",
  width: "min(206px, 26vh)",
  aspectRatio: "63 / 88",
  padding: 0,
  borderRadius: "10px",
  border: "1px solid rgba(215, 183, 124, 0.28)",
  background: "#12161f",
  boxShadow: "0 16px 36px rgba(0, 0, 0, 0.62)",
  overflow: "hidden",
  cursor: "pointer",
  pointerEvents: "auto",
  willChange: "transform",
  transition: "border-color 140ms ease, box-shadow 140ms ease",
  selectors: {
    '&[data-focused="true"]': {
      borderColor: brass,
      boxShadow:
        "0 24px 48px rgba(0, 0, 0, 0.78), 0 0 18px rgba(215, 183, 124, 0.36)",
    },
    '&[data-hidden-face="true"]': {
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const fanCardImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  pointerEvents: "none",
  userSelect: "none",
});

export const fanCardFallback = style({
  position: "absolute",
  inset: 0,
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  padding: "10px",
  background: "linear-gradient(155deg, #1b202b, #0e121a)",
  color: "#eee7db",
  textAlign: "left",
  fontFamily: shellTokens.serif,
  fontSize: "13px",
});

export const fanScrubWrap = style({
  width: "min(392px, 84vw)",
  display: "flex",
  alignItems: "center",
  gap: "12px",
  padding: "8px 16px",
  borderRadius: "999px",
  border: "1px solid rgba(215, 183, 124, 0.3)",
  background: smokedGlass,
  backdropFilter: "blur(14px)",
  boxShadow: "0 8px 24px rgba(0, 0, 0, 0.45)",
});

export const fanEmpty = style({
  padding: "22px 28px",
  borderRadius: "8px",
  border: "1px solid rgba(215, 183, 124, 0.28)",
  background: smokedGlass,
  color: "#bdb5a7",
  font: `400 15px/1.3 "Plus Jakarta Sans", system-ui, -apple-system, sans-serif`,
});

/* Return to your board pill — clears the top seat bar and "Viewing" caption cleanly */

export const returnSeatWrap = style({
  position: "absolute",
  left: "50%",
  top: "94px",
  transform: "translateX(-50%)",
  zIndex: 4,
  pointerEvents: "auto",
});

export const returnSeatButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  padding: "9px 18px",
  borderRadius: "8px",
  border: `1px solid ${brass}`,
  background: smokedGlass,
  backdropFilter: "blur(14px)",
  boxShadow: "0 10px 26px rgba(0, 0, 0, 0.48)",
  color: "#eee7db",
  font: `500 15px/1.15 ${shellTokens.serif}`,
  cursor: "pointer",
  selectors: {
    "&:hover": {
      borderColor: "#f0d7a0",
      background: "rgba(22, 27, 36, 0.94)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});
