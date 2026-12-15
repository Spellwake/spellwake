import { createThemeContract, assignVars, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import { feedbackTransition, standardMotion } from "../control-motion";
const f = createThemeContract({
  secondaryInk: null,
  panelFill: null,
  panelEdge: null,
  titleSize: null,
  copySize: null,
  noticeSize: null,
  surface: null,
  rim: null,
  symbol: null,
});
export const theme = style({
  vars: assignVars(f, {
    secondaryInk: t.color.muted,
    panelFill: t.color.surface,
    panelEdge: t.color.edge,
    titleSize: "19px",
    copySize: "14.5px",
    noticeSize: "17.5px",
    surface: t.color.menu,
    rim: t.color.headerEdge,
    symbol: t.color.ink,
  }),
  fontFamily: t.font.face,
  color: t.color.ink,
});
export const empty = style({
  fontFamily: t.font.face,
  textAlign: "center",
  display: "grid",
  placeItems: "center",
  gap: "10px",
  maxWidth: "100%",
  overflowWrap: "anywhere",
});

export const emptyCompact = style({
  gap: "8px",
  padding: "18px 4px 10px",
});

export const compactStageWrap = style({
  height: "86px",
  display: "grid",
  placeItems: "center",
  transform: "scale(0.58)",
  transformOrigin: "center center",
});

export const imprintedSeal = style({
  width: "60px",
  height: "60px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  background:
    "radial-gradient(circle at 50% 35%, rgba(255, 255, 255, 0.03) 0%, rgba(6, 8, 12, 0.72) 100%)",
  border: "1px solid rgba(255, 255, 255, 0.07)",
  boxShadow:
    "inset 0 2px 7px rgba(0, 0, 0, 0.62), 0 1px 0 rgba(255, 255, 255, 0.05)",
  color: "rgba(214, 183, 108, 0.58)",
});

export const imprintedSealCompact = style([
  imprintedSeal,
  {
    width: "48px",
    height: "48px",
  },
]);

export const loupeStage = style({
  position: "relative",
  width: "144px",
  height: "126px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const loupeCardBack = style({
  position: "absolute",
  width: "66px",
  height: "90px",
  borderRadius: "8px",
  border: "1px solid rgba(246, 233, 211, 0.14)",
  background:
    "linear-gradient(160deg, rgba(30, 36, 48, 0.72) 0%, rgba(14, 18, 26, 0.86) 100%)",
  transform: "translate(10px, 3px) rotate(7deg)",
  boxShadow: "0 10px 26px rgba(0, 0, 0, 0.42)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${loupeStage}:hover &`]: {
      transform: "translate(16px, 2px) rotate(11deg)",
    },
  },
});

export const loupeCardFront = style({
  position: "relative",
  width: "70px",
  height: "94px",
  borderRadius: "8px",
  padding: "7px",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  border: "1px solid rgba(246, 233, 211, 0.24)",
  background:
    "linear-gradient(165deg, rgba(36, 43, 58, 0.88) 0%, rgba(16, 20, 29, 0.95) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.18), 0 14px 32px rgba(0, 0, 0, 0.52)",
  transform: "translate(-7px, -2px) rotate(-5deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${loupeStage}:hover &`]: {
      transform: "translate(-11px, -5px) rotate(-8deg)",
    },
  },
});

export const loupeCardArt = style({
  flex: "0 0 40px",
  borderRadius: "4px",
  border: "1px solid rgba(246, 233, 211, 0.11)",
  background:
    "linear-gradient(135deg, rgba(232, 196, 122, 0.15) 0%, rgba(126, 184, 240, 0.09) 55%, rgba(16, 20, 29, 0.42) 100%)",
});

export const loupeCardLine = style({
  height: "4px",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.22)",
  width: "100%",
});

export const loupeCardLineShort = style({
  height: "4px",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.13)",
  width: "66%",
});

export const loupeGlass = style({
  position: "absolute",
  zIndex: 2,
  width: "50px",
  height: "50px",
  transform:
    "translate3d(var(--loupe-x, 20px), var(--loupe-y, 12px), 0) rotate(var(--loupe-rot, 0deg))",
  willChange: "transform",
});

export const loupeLens = style({
  position: "relative",
  zIndex: 2,
  width: "50px",
  height: "50px",
  borderRadius: "50%",
  boxSizing: "border-box",
  border: "2px solid rgba(232, 196, 122, 0.72)",
  background:
    "radial-gradient(circle at 30% 26%, rgba(255, 248, 228, 0.26) 0%, rgba(186, 224, 255, 0.06) 44%, rgba(12, 16, 24, 0.30) 100%)",
  backdropFilter: "blur(4px) brightness(1.24) contrast(1.06) saturate(1.2)",
  WebkitBackdropFilter:
    "blur(4px) brightness(1.24) contrast(1.06) saturate(1.2)",
  boxShadow:
    "inset 0 1.5px 2px rgba(255, 250, 236, 0.44), inset 0 -2px 6px rgba(0, 0, 0, 0.32), 0 10px 24px rgba(0, 0, 0, 0.56)",
});

export const loupeHandle = style({
  position: "absolute",
  zIndex: 1,
  left: "50%",
  top: "50%",
  width: "6.5px",
  height: "21px",
  marginLeft: "-3.25px",
  borderRadius: "0 0 999px 999px",
  transformOrigin: "3.25px 0px",
  transform: "rotate(-45deg) translateY(23px)",
  background:
    "linear-gradient(180deg, rgba(236, 206, 142, 0.88) 0%, rgba(164, 130, 72, 0.72) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 250, 234, 0.5), 0 5px 12px rgba(0, 0, 0, 0.52)",
});

/* Search-prompt illustration: fanned 3-card catalogue + frosted search bar */

export const searchStage = style({
  position: "relative",
  width: "152px",
  height: "126px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

const searchCardBase = {
  position: "absolute",
  width: "58px",
  height: "82px",
  borderRadius: "8px",
  border: "1px solid rgba(246, 233, 211, 0.16)",
  background:
    "linear-gradient(160deg, rgba(30, 36, 48, 0.78) 0%, rgba(14, 18, 26, 0.90) 100%)",
  boxShadow: "0 10px 26px rgba(0, 0, 0, 0.44)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
} as const;

export const searchCardLeft = style({
  ...searchCardBase,
  transform: "translate(-26px, 2px) rotate(-14deg)",
  selectors: {
    [`${searchStage}:hover &`]: {
      transform: "translate(-32px, 1px) rotate(-18deg)",
    },
  },
});

export const searchCardRight = style({
  ...searchCardBase,
  transform: "translate(26px, 2px) rotate(14deg)",
  selectors: {
    [`${searchStage}:hover &`]: {
      transform: "translate(32px, 1px) rotate(18deg)",
    },
  },
});

export const searchCardCenter = style({
  position: "relative",
  zIndex: 1,
  width: "64px",
  height: "88px",
  borderRadius: "8px",
  padding: "6px",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  border: "1px solid rgba(246, 233, 211, 0.25)",
  background:
    "linear-gradient(165deg, rgba(38, 46, 62, 0.90) 0%, rgba(16, 20, 29, 0.96) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.18), 0 14px 32px rgba(0, 0, 0, 0.54)",
  transform: "translateY(-6px)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${searchStage}:hover &`]: {
      transform: "translateY(-10px)",
    },
  },
});

export const searchCardArt = style({
  flex: "0 0 38px",
  borderRadius: "4px",
  border: "1px solid rgba(246, 233, 211, 0.12)",
  background:
    "linear-gradient(135deg, rgba(126, 184, 240, 0.16) 0%, rgba(232, 196, 122, 0.14) 58%, rgba(16, 20, 29, 0.42) 100%)",
});

export const searchCardLine = style({
  height: "4px",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.22)",
  width: "100%",
});

export const searchCardLineShort = style({
  height: "4px",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.13)",
  width: "62%",
});

export const searchPill = style({
  position: "absolute",
  zIndex: 2,
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  width: "106px",
  height: "28px",
  padding: "0 10px",
  boxSizing: "border-box",
  borderRadius: "999px",
  border: "1px solid rgba(246, 233, 211, 0.44)",
  background:
    "linear-gradient(180deg, rgba(32, 38, 52, 0.72) 0%, rgba(15, 19, 28, 0.84) 100%)",
  backdropFilter: "blur(6px) brightness(1.18) saturate(1.15)",
  WebkitBackdropFilter: "blur(6px) brightness(1.18) saturate(1.15)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 250, 236, 0.28), 0 10px 24px rgba(0, 0, 0, 0.56)",
  transform:
    "translate3d(var(--search-x, 0px), var(--search-y, 26px), 0) rotate(var(--search-rot, 0deg))",
  willChange: "transform",
});

export const searchPillIcon = style({
  position: "relative",
  width: "11px",
  height: "11px",
  flexShrink: 0,
  borderRadius: "50%",
  border: "1.75px solid rgba(242, 222, 176, 0.85)",
  boxSizing: "border-box",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      right: "-3px",
      bottom: "-3px",
      width: "4px",
      height: "1.75px",
      borderRadius: "999px",
      background: "rgba(242, 222, 176, 0.85)",
      transform: "rotate(45deg)",
    },
  },
});

export const searchPillBars = style({
  display: "flex",
  alignItems: "center",
  gap: "5px",
  flex: 1,
});

export const searchPillBar = style({
  height: "3.5px",
  width: "42px",
  borderRadius: "999px",
  background: "rgba(246, 233, 211, 0.36)",
});

export const searchPillBarShort = style({
  height: "3.5px",
  width: "16px",
  borderRadius: "999px",
  background: "rgba(186, 230, 253, 0.34)",
});

/* Conversation empty-state illustration: layered chat bubbles */

export const convStage = style({
  position: "relative",
  width: "148px",
  height: "118px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const convBubbleBack = style({
  position: "absolute",
  width: "82px",
  height: "46px",
  padding: "10px 12px",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "6px",
  borderRadius: "14px 14px 14px 4px",
  border: "1px solid rgba(246, 233, 211, 0.18)",
  background:
    "linear-gradient(160deg, rgba(32, 38, 52, 0.84) 0%, rgba(14, 18, 26, 0.94) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.14), 0 12px 28px rgba(0, 0, 0, 0.46)",
  transform: "translate(-22px, -16px) rotate(-5deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${convStage}:hover &`]: {
      transform: "translate(-26px, -20px) rotate(-8deg)",
    },
  },
});

export const convBubbleFront = style({
  position: "absolute",
  zIndex: 2,
  width: "88px",
  height: "50px",
  padding: "0 16px",
  boxSizing: "border-box",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  borderRadius: "14px 14px 4px 14px",
  border: "1px solid rgba(232, 196, 122, 0.38)",
  background:
    "linear-gradient(160deg, rgba(46, 38, 28, 0.78) 0%, rgba(16, 18, 26, 0.92) 100%)",
  backdropFilter: "blur(8px) brightness(1.12)",
  WebkitBackdropFilter: "blur(8px) brightness(1.12)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 244, 218, 0.24), 0 14px 28px rgba(0, 0, 0, 0.54)",
  transform:
    "translate3d(var(--conv-x, 18px), var(--conv-y, 16px), 0) rotate(var(--conv-rot, 0deg))",
  willChange: "transform",
});

export const convDot = style({
  width: "6px",
  height: "6px",
  borderRadius: "50%",
  background: "linear-gradient(180deg, #f8e7be 0%, #d7b269 100%)",
  boxShadow: "0 0 8px rgba(232, 196, 122, 0.42)",
});

export const convDotMuted = style({
  width: "6px",
  height: "6px",
  borderRadius: "50%",
  background: "rgba(232, 196, 122, 0.48)",
});

/* Players search empty-state illustration: player card + floating optical loupe */

export const playersStage = style({
  position: "relative",
  width: "144px",
  height: "124px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const playersCardBack = style({
  position: "absolute",
  width: "70px",
  height: "90px",
  borderRadius: "10px",
  border: "1px solid rgba(246, 233, 211, 0.14)",
  background:
    "linear-gradient(160deg, rgba(30, 36, 48, 0.72) 0%, rgba(14, 18, 26, 0.88) 100%)",
  boxShadow: "0 10px 26px rgba(0, 0, 0, 0.44)",
  transform: "translate(14px, 4px) rotate(8deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${playersStage}:hover &`]: {
      transform: "translate(20px, 3px) rotate(12deg)",
    },
  },
});

export const playersCardFront = style({
  position: "relative",
  width: "74px",
  height: "94px",
  borderRadius: "10px",
  padding: "10px 8px 9px",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  border: "1px solid rgba(246, 233, 211, 0.24)",
  background:
    "linear-gradient(165deg, rgba(36, 43, 58, 0.88) 0%, rgba(16, 20, 29, 0.95) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.18), 0 14px 32px rgba(0, 0, 0, 0.52)",
  transform: "translate(-10px, -2px) rotate(-5deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${playersStage}:hover &`]: {
      transform: "translate(-14px, -5px) rotate(-8deg)",
    },
  },
});

export const playersAvatar = style({
  width: "36px",
  height: "36px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  border: "1px solid rgba(255, 255, 255, 0.14)",
  background:
    "radial-gradient(circle at 35% 30%, rgba(255, 255, 255, 0.1), rgba(16, 20, 29, 0.72) 72%)",
  marginBottom: "2px",
});

export const playersAvatarIcon = style({
  color: "rgba(255, 255, 255, 0.34)",
});

export const playersGlass = style({
  position: "absolute",
  zIndex: 2,
  width: "50px",
  height: "50px",
  transform:
    "translate3d(var(--players-x, 20px), var(--players-y, 12px), 0) rotate(var(--players-rot, 0deg))",
  willChange: "transform",
});

/* Ranked empty-state illustration: obsidian match ledger + floating gold crest */

export const rankedStage = style({
  position: "relative",
  width: "144px",
  height: "124px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const rankedCardBack = style({
  position: "absolute",
  width: "66px",
  height: "88px",
  borderRadius: "8px",
  border: "1px solid rgba(246, 233, 211, 0.14)",
  background:
    "linear-gradient(160deg, rgba(30, 36, 48, 0.74) 0%, rgba(14, 18, 26, 0.88) 100%)",
  boxShadow: "0 10px 26px rgba(0, 0, 0, 0.44)",
  transform: "translate(14px, 4px) rotate(9deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${rankedStage}:hover &`]: {
      transform: "translate(20px, 3px) rotate(13deg)",
    },
  },
});

export const rankedCardFront = style({
  position: "relative",
  width: "70px",
  height: "92px",
  borderRadius: "8px",
  padding: "8px",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  border: "1px solid rgba(246, 233, 211, 0.24)",
  background:
    "linear-gradient(165deg, rgba(36, 43, 58, 0.88) 0%, rgba(16, 20, 29, 0.95) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.18), 0 14px 32px rgba(0, 0, 0, 0.52)",
  transform: "translate(-10px, -2px) rotate(-6deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${rankedStage}:hover &`]: {
      transform: "translate(-14px, -5px) rotate(-9deg)",
    },
  },
});

export const rankedMedallion = style({
  position: "absolute",
  zIndex: 2,
  width: "48px",
  height: "48px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  border: "2px solid rgba(232, 196, 122, 0.68)",
  background:
    "radial-gradient(circle at 30% 26%, rgba(255, 246, 218, 0.28) 0%, rgba(72, 54, 28, 0.58) 54%, rgba(14, 16, 22, 0.80) 100%)",
  backdropFilter: "blur(5px) brightness(1.2) saturate(1.2)",
  WebkitBackdropFilter: "blur(5px) brightness(1.2) saturate(1.2)",
  boxShadow:
    "inset 0 1.5px 2px rgba(255, 250, 236, 0.42), 0 10px 24px rgba(0, 0, 0, 0.56)",
  transform:
    "translate3d(var(--ranked-x, 20px), var(--ranked-y, 12px), 0) rotate(var(--ranked-rot, 0deg))",
  willChange: "transform",
});

export const rankedTrophyIcon = style({
  color: "rgba(242, 222, 176, 0.94)",
  display: "block",
  filter: "drop-shadow(0 1px 4px rgba(0, 0, 0, 0.48))",
});

/* Tables empty-state illustration: obsidian tabletop playmat with seats + crossed-swords crest */

export const tablesStage = style({
  position: "relative",
  width: "156px",
  height: "124px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const tablesMat = style({
  position: "relative",
  zIndex: 1,
  width: "100px",
  height: "64px",
  borderRadius: t.radius.md,
  padding: "8px 11px",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  border: "1px solid rgba(246, 233, 211, 0.24)", /* token-allow: empty-state illustration rim */
  background:
    "linear-gradient(165deg, rgba(36, 43, 58, 0.90) 0%, rgba(16, 20, 29, 0.96) 100%)", /* token-allow: empty-state illustration surface */
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.18), 0 14px 32px rgba(0, 0, 0, 0.52)",
  transform: "translate(-8px, -2px) rotate(-3deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${tablesStage}:hover &`]: {
      transform: "translate(-11px, -4px) rotate(-5deg)",
    },
  },
});

export const tablesMatZoneRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
});

export const tablesMatSlot = style({
  width: "24px",
  height: "15px",
  borderRadius: t.radius.sm, /* token-allow: empty-state illustration card slot */
  border: "1px solid rgba(246, 233, 211, 0.14)", /* token-allow: empty-state illustration zone */
  background: "rgba(246, 233, 211, 0.05)", /* token-allow: empty-state illustration zone */
});

export const tablesMatDivider = style({
  height: "1px",
  width: "100%",
  background:
    "linear-gradient(90deg, transparent 0%, rgba(232, 196, 122, 0.30) 50%, transparent 100%)", /* token-allow: empty-state illustration rule */
});

const tablesSeatBase = {
  position: "absolute",
  width: "16px",
  height: "16px",
  borderRadius: "50%",
  border: "1px solid rgba(246, 233, 211, 0.22)", /* token-allow: empty-state illustration seat */
  background:
    "linear-gradient(160deg, rgba(34, 41, 56, 0.86) 0%, rgba(14, 18, 26, 0.94) 100%)", /* token-allow: empty-state illustration seat */
  boxShadow: t.shadow.card,
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
} as const;

export const tablesSeatTopLeft = style({
  ...tablesSeatBase,
  transform: "translate(-34px, -42px)",
  selectors: {
    [`${tablesStage}:hover &`]: {
      transform: "translate(-38px, -46px)",
    },
  },
});

export const tablesSeatTopRight = style({
  ...tablesSeatBase,
  transform: "translate(16px, -45px)",
  selectors: {
    [`${tablesStage}:hover &`]: {
      transform: "translate(18px, -49px)",
    },
  },
});

export const tablesSeatBottomLeft = style({
  ...tablesSeatBase,
  transform: "translate(-30px, 41px)",
  selectors: {
    [`${tablesStage}:hover &`]: {
      transform: "translate(-34px, 45px)",
    },
  },
});

export const tablesSeatBottomRight = style({
  ...tablesSeatBase,
  transform: "translate(20px, 38px)",
  selectors: {
    [`${tablesStage}:hover &`]: {
      transform: "translate(24px, 42px)",
    },
  },
});

export const tablesMedallion = style({
  position: "absolute",
  zIndex: 2,
  width: "46px",
  height: "46px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  border: "2px solid rgba(232, 196, 122, 0.68)", /* token-allow: empty-state illustration medallion */
  background:
    "radial-gradient(circle at 30% 26%, rgba(255, 246, 218, 0.28) 0%, rgba(72, 54, 28, 0.58) 54%, rgba(14, 16, 22, 0.80) 100%)", /* token-allow: empty-state illustration medallion */
  backdropFilter: "blur(5px) brightness(1.2) saturate(1.2)", /* token-allow: empty-state illustration lens */
  WebkitBackdropFilter: "blur(5px) brightness(1.2) saturate(1.2)", /* token-allow: empty-state illustration lens */
  boxShadow:
    "inset 0 1.5px 2px rgba(255, 250, 236, 0.42), 0 10px 24px rgba(0, 0, 0, 0.56)",
  transform:
    "translate3d(var(--tables-x, 28px), var(--tables-y, 16px), 0) rotate(var(--tables-rot, 0deg))",
  willChange: "transform",
});

export const tablesSwordsIcon = style({
  color: "rgba(242, 222, 176, 0.94)", /* token-allow: empty-state illustration gold icon */
  display: "block",
  filter: "drop-shadow(0 1px 4px rgba(0, 0, 0, 0.48))",
});

/* Updates empty-state illustration: stacked notice cards + floating chime disc */

export const updatesStage = style({
  position: "relative",
  width: "152px",
  height: "118px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const updatesCardBack = style({
  position: "absolute",
  width: "96px",
  height: "32px",
  padding: "0 10px",
  boxSizing: "border-box",
  display: "flex",
  alignItems: "center",
  gap: "8px",
  borderRadius: "9px",
  border: "1px solid rgba(246, 233, 211, 0.14)",
  background:
    "linear-gradient(160deg, rgba(30, 36, 48, 0.72) 0%, rgba(14, 18, 26, 0.88) 100%)",
  boxShadow: "0 10px 22px rgba(0, 0, 0, 0.42)",
  transform: "translate(-10px, -20px) rotate(-4deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${updatesStage}:hover &`]: {
      transform: "translate(-14px, -25px) rotate(-6deg)",
    },
  },
});

export const updatesCardFront = style({
  position: "relative",
  zIndex: 1,
  width: "106px",
  height: "38px",
  padding: "0 11px",
  boxSizing: "border-box",
  display: "flex",
  alignItems: "center",
  gap: "9px",
  borderRadius: "10px",
  border: "1px solid rgba(246, 233, 211, 0.24)",
  background:
    "linear-gradient(165deg, rgba(36, 43, 58, 0.90) 0%, rgba(16, 20, 29, 0.96) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.18), 0 14px 30px rgba(0, 0, 0, 0.52)",
  transform: "translate(-4px, 4px) rotate(2deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${updatesStage}:hover &`]: {
      transform: "translate(-8px, 6px) rotate(4deg)",
    },
  },
});

export const updatesAvatarDot = style({
  width: "14px",
  height: "14px",
  borderRadius: "50%",
  flexShrink: 0,
  border: "1px solid rgba(232, 196, 122, 0.28)",
  background:
    "linear-gradient(135deg, rgba(232, 196, 122, 0.22) 0%, rgba(126, 184, 240, 0.12) 100%)",
});

export const updatesLines = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "4px",
});

export const updatesBell = style({
  position: "absolute",
  zIndex: 2,
  width: "44px",
  height: "44px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  border: "1.75px solid rgba(232, 196, 122, 0.54)",
  background:
    "radial-gradient(circle at 30% 26%, rgba(255, 248, 232, 0.22) 0%, rgba(34, 30, 26, 0.58) 54%, rgba(12, 16, 24, 0.78) 100%)",
  backdropFilter: "blur(5px) brightness(1.2) saturate(1.15)",
  WebkitBackdropFilter: "blur(5px) brightness(1.2) saturate(1.15)",
  boxShadow:
    "inset 0 1.5px 2px rgba(255, 250, 236, 0.34), 0 10px 24px rgba(0, 0, 0, 0.56)",
  transform:
    "translate3d(var(--updates-x, 34px), var(--updates-y, -10px), 0) rotate(var(--updates-rot, 0deg))",
  willChange: "transform",
});

export const updatesBellDome = style({
  position: "relative",
  width: "16px",
  height: "15px",
  borderRadius: "8px 8px 3px 3px",
  border: "1.75px solid rgba(242, 222, 176, 0.88)",
  borderBottomWidth: "2px",
  boxSizing: "border-box",
  transform: "translateY(-1px)",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      left: "50%",
      bottom: "-5px",
      width: "5px",
      height: "3px",
      marginLeft: "-2.5px",
      borderRadius: "0 0 999px 999px",
      background: "rgba(242, 222, 176, 0.88)",
    },
  },
});

/* Market & Purchases empty-state illustration: ledger card + floating gold tag */

export const marketStage = style({
  position: "relative",
  width: "148px",
  height: "122px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const marketSlipBack = style({
  position: "absolute",
  width: "88px",
  height: "62px",
  borderRadius: "9px",
  border: "1px solid rgba(246, 233, 211, 0.14)",
  background:
    "linear-gradient(160deg, rgba(30, 36, 48, 0.72) 0%, rgba(14, 18, 26, 0.88) 100%)",
  boxShadow: "0 10px 24px rgba(0, 0, 0, 0.42)",
  transform: "translate(12px, -12px) rotate(6deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${marketStage}:hover &`]: {
      transform: "translate(18px, -15px) rotate(9deg)",
    },
  },
});

export const marketSlipFront = style({
  position: "relative",
  zIndex: 1,
  width: "96px",
  height: "66px",
  borderRadius: "10px",
  padding: "12px 13px",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "7px",
  border: "1px solid rgba(246, 233, 211, 0.24)",
  background:
    "linear-gradient(165deg, rgba(36, 43, 58, 0.90) 0%, rgba(16, 20, 29, 0.96) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.18), 0 14px 32px rgba(0, 0, 0, 0.52)",
  transform: "translate(-10px, 2px) rotate(-3deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${marketStage}:hover &`]: {
      transform: "translate(-14px, 0px) rotate(-5deg)",
    },
  },
});

export const marketCoin = style({
  position: "absolute",
  zIndex: 2,
  width: "46px",
  height: "46px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  border: "2px solid rgba(232, 196, 122, 0.68)",
  background:
    "radial-gradient(circle at 30% 26%, rgba(255, 246, 218, 0.28) 0%, rgba(72, 54, 28, 0.58) 54%, rgba(14, 16, 22, 0.80) 100%)",
  backdropFilter: "blur(5px) brightness(1.2) saturate(1.2)",
  WebkitBackdropFilter: "blur(5px) brightness(1.2) saturate(1.2)",
  boxShadow:
    "inset 0 1.5px 2px rgba(255, 250, 236, 0.42), 0 10px 24px rgba(0, 0, 0, 0.56)",
  transform:
    "translate3d(var(--market-x, 26px), var(--market-y, 14px), 0) rotate(var(--market-rot, 0deg))",
  willChange: "transform",
});

export const marketTagIcon = style({
  color: "rgba(242, 222, 176, 0.90)",
  display: "block",
  filter: "drop-shadow(0 1px 4px rgba(0, 0, 0, 0.45))",
});

/* Predictions empty-state illustration: rising trend card + Yes/No pill */

export const predStage = style({
  position: "relative",
  width: "152px",
  height: "122px",
  padding: "14px 20px",
  margin: "-14px -20px 6px",
  boxSizing: "content-box",
  display: "grid",
  placeItems: "center",
  pointerEvents: "auto",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const predCard = style({
  position: "relative",
  zIndex: 1,
  width: "102px",
  height: "70px",
  borderRadius: "10px",
  padding: "12px 14px",
  boxSizing: "border-box",
  display: "flex",
  alignItems: "flex-end",
  justifyContent: "space-between",
  gap: "8px",
  border: "1px solid rgba(246, 233, 211, 0.24)",
  background:
    "linear-gradient(165deg, rgba(36, 43, 58, 0.90) 0%, rgba(16, 20, 29, 0.96) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 232, 0.18), 0 14px 32px rgba(0, 0, 0, 0.52)",
  transform: "translate(-4px, -6px) rotate(-2deg)",
  transition: "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${predStage}:hover &`]: {
      transform: "translate(-6px, -10px) rotate(-4deg)",
    },
  },
});

export const predBar = style({
  flex: 1,
  borderRadius: "3px 3px 2px 2px",
  background: "rgba(246, 233, 211, 0.18)",
});

export const predBarAccent = style({
  flex: 1,
  borderRadius: "3px 3px 2px 2px",
  background:
    "linear-gradient(180deg, rgba(232, 196, 122, 0.56) 0%, rgba(232, 196, 122, 0.16) 100%)",
});

export const predPill = style({
  position: "absolute",
  zIndex: 2,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  width: "84px",
  height: "28px",
  padding: "0 10px",
  boxSizing: "border-box",
  borderRadius: "999px",
  border: "1px solid rgba(246, 233, 211, 0.42)",
  background:
    "linear-gradient(180deg, rgba(32, 38, 52, 0.76) 0%, rgba(15, 19, 28, 0.88) 100%)",
  backdropFilter: "blur(6px) brightness(1.18) saturate(1.15)",
  WebkitBackdropFilter: "blur(6px) brightness(1.18) saturate(1.15)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 250, 236, 0.28), 0 10px 24px rgba(0, 0, 0, 0.56)",
  transform:
    "translate3d(var(--pred-x, 16px), var(--pred-y, 24px), 0) rotate(var(--pred-rot, 0deg))",
  willChange: "transform",
});

export const predDotYes = style({
  width: "7px",
  height: "7px",
  borderRadius: "50%",
  background: "#70df9a",
  boxShadow: "0 0 8px rgba(112, 223, 154, 0.5)",
});

export const predDotNo = style({
  width: "7px",
  height: "7px",
  borderRadius: "50%",
  background: "#e39a94",
  boxShadow: "0 0 8px rgba(227, 154, 148, 0.45)",
});

export const predPillDivider = style({
  width: "1px",
  height: "12px",
  background: "rgba(246, 233, 211, 0.22)",
});

export const panel = style({
  width: "100%",
  minHeight: "160px",
  padding: "24px",
  border: `1px solid ${f.panelEdge}`,
  borderRadius: "14px",
  background: f.panelFill,
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  boxShadow:
    "inset 0 1px 0 rgba(250, 238, 214, 0.16), 0 12px 32px rgba(0, 0, 0, 0.36)",
  alignContent: "center",
});
export const title = style({
  margin: 0,
  fontFamily: '"Lora", Georgia, serif',
  fontSize: f.titleSize,
  fontWeight: 500,
  lineHeight: 1.2,
});
export const titleCompact = style({
  margin: 0,
  fontFamily: '"Lora", Georgia, serif',
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1.25,
  color: t.ink.secondary,
});
export const quiet = style({
  color: f.secondaryInk,
  fontFamily: t.font.display,
  fontStyle: "italic",
  fontSize: "18.5px",
  lineHeight: 1.35,
  margin: 0,
});
export const contained = style({
  margin: 0,
  color: "#e8deca",
  font: `italic 22px/1.25 ${t.font.display}`,
});
export const emptyAction = style({ marginTop: ".95em" });
export const host = style({ width: "100%", minWidth: 0, position: "relative" });
export const group = style({
  display: "grid",
  justifyItems: "end",
  gap: ".3em",
  width: "100%",
  minWidth: 0,
});
export const floating = style({
  position: "absolute",
  inset: "auto",
  bottom: 0,
  right: 0,
  margin: 0,
  padding: 0,
  border: 0,
  background: "transparent",
  overflow: "visible",
  pointerEvents: "none",
  color: "inherit",
  width: "100%",
  maxWidth: "none",
  selectors: { "&[popover]:not(:popover-open)": { display: "none" } },
  "@supports": {
    "(anchor-name: --notification-anchor)": {
      selectors: {
        "&[popover]": {
          position: "fixed",
          bottom: "anchor(bottom)",
          right: "anchor(right)",
          width: "anchor-size(width)",
          positionVisibility: "anchors-visible",
        },
      },
    },
  },
});
export const message = style({
  margin: 0,
  maxWidth: "100%",
  overflowWrap: "anywhere",
  boxSizing: "border-box",
});
export const toast = style({
  display: "flex",
  alignItems: "center",
  justifySelf: "end",
  gap: ".38em",
  minHeight: "2.25em",
  border: "1px solid",
  borderColor: "transparent",
  borderRadius: ".4em",
  background: `${f.surface} padding-box, ${f.rim} border-box`,
  boxShadow:
    "inset 0 1px 2px #ffffff0d, inset 0 -1px 2px #0004, 0 2px 4px #0007",
  "@media": {
    "(forced-colors: active)": {
      background: "Canvas",
      color: "CanvasText",
      borderColor: "CanvasText",
      boxShadow: "none",
    },
  },
  padding: ".28em .58em",
  color: t.color.ink,
  fontSize: f.noticeSize,
  lineHeight: 1.2,
  pointerEvents: "auto",
});
export const success = style({
  vars: {
    [f.surface]:
      "linear-gradient(177deg, #2f4131, #17251e 23%, #15231d 71%, #1c2b21)",
    [f.rim]:
      "linear-gradient(174deg, #a0a478, #738453 40%, #677d4e 74%, #899a67)",
    [f.symbol]: "#edebb7",
  },
  borderRadius: ".85em",
});
export const warning = style({
  width: "min(100%, 18em)",
  fontSize: "1.07em",
  minHeight: "2.3em",
  vars: {
    [f.surface]:
      "linear-gradient(172deg, #363025, #25241f 21%, #201f1b 72%, #29261f)",
    [f.rim]:
      "linear-gradient(165deg, #cba66d, #ac8a59 48%, #94734c 80%, #bf995f)",
    [f.symbol]: "#e7b962",
  },
  borderRadius: ".85em",
});
export const dismissible = style({ minWidth: "min(100%, 15.5em)" });
export const icon = style({
  color: f.symbol,
  flex: "0 0 auto",
  width: "1.3em",
  height: "1.3em",
  strokeWidth: 1.3,
});
export const close = style({
  display: "grid",
  placeItems: "center",
  marginInlineStart: "auto",
  width: "1.5em",
  height: "1.5em",
  flexShrink: 0,
  padding: 0,
  font: "inherit",
  color: "inherit",
  background: "transparent",
  border: 0,
  borderRadius: ".25em",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: 1,
    },
    "&:hover": { background: t.color.emphasis },
  },
  "@media": {
    // A finger needs 44 real pixels; the negative margin keeps the toast's own size.
    "(pointer: coarse)": {
      width: "44PX",
      height: "44PX",
      marginBlock: "-10PX",
      marginInlineEnd: "-10PX",
    },
    [standardMotion]: {
      transition: `transform ${feedbackTransition}`,
      selectors: { "&:active": { transform: "scale(.92)" } },
    },
  },
});
export const inline = style({ justifySelf: "center", textAlign: "center" });
export const srOnly = style({
  position: "absolute",
  width: 1,
  height: 1,
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
});
