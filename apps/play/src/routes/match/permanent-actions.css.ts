import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { glassEdge } from "../../components/shell/glass.css";

export const layer = style({
  position: "absolute",
  inset: 0,
  zIndex: 1,
  pointerEvents: "auto",
});
export const wheel = style({
  position: "absolute",
  boxSizing: "border-box",
  transform: "translate(-50%, -50%)",
  borderRadius: "50%",
  overflow: "hidden",
  border: `2px solid ${t.ink.inverse}`,
  background: t.glass.elevated,
  boxShadow: t.shadow.modal,
});
export const hub = style({
  position: "absolute",
  inset: "34%",
  display: "grid",
  placeItems: "center",
  borderRadius: "50%",
  background: t.glass.elevated,
  border: `1px solid ${glassEdge}`,
  boxShadow: t.shadow.card,
  pointerEvents: "none",
});
globalStyle(`${hub} img`, {
  width: "75%",
  height: "75%",
  filter: "brightness(.62)",
});
export const color = style({
  position: "absolute",
  inset: 0,
  border: 0,
  cursor: "pointer",
  filter: "brightness(.77) saturate(.85)",
  padding: 0,
  selectors: {
    "&:first-child:nth-last-child(3)::after": {
      content: '""',
      position: "absolute",
      inset: "0 -1px 0 auto",
      width: "2PX",
      background: t.ink.inverse,
    },
    '&[data-symbol="W"]': {
      background: "#f8f1d5" /* token-allow: white mana */,
    },
    '&[data-symbol="U"]': {
      background:
        "linear-gradient(135deg,#cff1ff,#84b5db 85%)" /* token-allow: blue mana */,
    },
    '&[data-symbol="B"]': {
      background: "#ab9baa" /* token-allow: black mana */,
    },
    '&[data-symbol="R"]': {
      background:
        "linear-gradient(225deg,#ffc7a4,#d8866c 85%)" /* token-allow: red mana */,
    },
    '&[data-symbol="G"]': {
      background: "#88c7a1" /* token-allow: green mana */,
    },
    '&[data-symbol="C"]': {
      background: "#bebfbd" /* token-allow: colorless mana */,
    },
    "&:hover, &:focus-visible": { filter: "brightness(1)" },
    "&:disabled": { filter: "saturate(.45)" },
  },
});
globalStyle(`${color} img`, {
  position: "absolute",
  width: "26%",
  height: "26%",
  transform: "translate(-50%, -50%)",
});
globalStyle(
  `${color}:first-child:nth-last-child(3) img, ${color}:nth-child(2):nth-last-child(2) img`,
  {
    width: "52%",
  },
);
