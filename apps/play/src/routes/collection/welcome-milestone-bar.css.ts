import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const compact = ':root[data-shell="compact"] &';
const wide = ':root:not([data-shell="compact"]) &';

export const bar = style({
  flexShrink: 0,
  width: "min(760px, calc(100% - 24px))",
  margin: "0 auto 8px",
  padding: "10px 14px",
  borderRadius: "14px",
  background:
    "linear-gradient(180deg, rgba(25, 29, 39, 0.78), rgba(16, 20, 29, 0.86))",
  backdropFilter: "blur(20px) saturate(1.12)",
  WebkitBackdropFilter: "blur(20px) saturate(1.12)",
  border: "1px solid rgba(255, 255, 255, 0.1)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.08), 0 12px 30px rgba(0, 0, 0, 0.28)",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  flexWrap: "wrap",
  selectors: {
    [`${compact}[data-place="edge"]`]: { display: "none" },
    [`${wide}[data-place="list"]`]: { display: "none" },
  },
});

export const meta = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
});

export const label = style({
  fontFamily: shellTokens.serif,
  fontSize: "13.5px",
  fontWeight: 500,
  color: shellTokens.ink,
  whiteSpace: "nowrap",
});

export const progressText = style({
  fontFamily: t.font.mono,
  fontSize: "11.5px",
  color: "rgba(232, 213, 174, 0.84)",
  whiteSpace: "nowrap",
});

export const steps = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  margin: 0,
  padding: 0,
  listStyle: "none",
  flexWrap: "wrap",
});

export const step = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: "4px 9px",
  borderRadius: "999px",
  fontFamily: t.font.mono,
  fontSize: "11px",
  color: "rgba(218, 224, 235, 0.64)",
  background: "rgba(255, 255, 255, 0.04)",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  selectors: {
    '&[data-claimed="true"]': {
      color: "#f6e5be",
      background: "rgba(215, 183, 124, 0.16)",
      borderColor: "rgba(215, 183, 124, 0.42)",
    },
    '&[data-next="true"]': {
      color: shellTokens.ink,
      borderColor: "rgba(255, 255, 255, 0.2)",
    },
  },
});

export const check = style({
  width: "11px",
  height: "11px",
  color: "#e6c47a",
});
