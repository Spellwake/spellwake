import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { navigationGlass, glassEdge } from "../../components/shell/glass.css";

export const layer = style({
  position: "absolute",
  inset: 0,
  zIndex: 1,
  pointerEvents: "auto",
});
export const choices = style({
  position: "absolute",
  transform: "translate(-50%, -100%)",
  display: "grid",
  gap: "4px",
  maxHeight: "min(48vh, 225px)",
  overflowY: "auto",
  maxWidth: "min(195PX, 85vw)",
  padding: "3px",
});
export const ability = style({
  ...navigationGlass,
  border: `1px solid ${t.ink.gold}`,
  minHeight: "36PX",
  padding: "6PX 16PX",
  borderRadius: t.radius.pill,
  font: `600 ${t.type.sm}/1.2 ${t.font.face}`,
  color: t.ink.ivory,
  cursor: "pointer",
  boxShadow: t.shadow.card,
  selectors: {
    "&:hover": { background: t.glass.elevated, color: t.ink.goldBright },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "1px",
    },
  },
});
export const wheel = style({
  position: "absolute",
  width: "108PX",
  height: "108PX",
  transform: "translate(-50%, -50%)",
  borderRadius: "50%",
  overflow: "hidden",
  border: `2px solid ${glassEdge}`,
  background: t.glass.elevated,
  boxShadow: t.shadow.modal,
});
export const hub = style({
  position: "absolute",
  inset: "30%",
  borderRadius: "50%",
  background: t.glass.elevated,
  border: `1px solid ${glassEdge}`,
  boxShadow: t.shadow.card,
});
export const color = style({
  position: "absolute",
  inset: 0,
  border: 0,
  cursor: "pointer",
  padding: 0,
  selectors: {
    '&[data-symbol="W"]': {
      background: "#f8f1d5" /* token-allow: white mana */,
    },
    '&[data-symbol="U"]': {
      background: "#83c4ed" /* token-allow: blue mana */,
    },
    '&[data-symbol="B"]': {
      background: "#ab9baa" /* token-allow: black mana */,
    },
    '&[data-symbol="R"]': { background: "#ec8e72" /* token-allow: red mana */ },
    '&[data-symbol="G"]': {
      background: "#88c7a1" /* token-allow: green mana */,
    },
    '&[data-symbol="C"]': {
      background: "#bebfbd" /* token-allow: colorless mana */,
    },
    "&:hover, &:focus-visible": { background: t.ink.ivoryHover },
    "&:disabled": { filter: "saturate(.45)" },
  },
});
globalStyle(`${color} img`, {
  position: "absolute",
  width: "25PX",
  height: "25PX",
  transform: "translate(-50%, -50%)",
});
