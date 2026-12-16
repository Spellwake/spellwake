import { keyframes, style } from "@vanilla-extract/css";
import { cssEase, motionLanguage, standardMotion } from "@spellwake/ui/motion";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const content = style({
  display: "grid",
  textAlign: "center",
  paddingBlockStart: "10px",
  fontFamily: t.font.face,
});
export const mark = style({
  width: "48px",
  height: "48px",
  margin: "0 auto 16px",
});
export const heading = style({
  fontFamily: t.font.display,
  fontSize: t.type.display,
  fontWeight: 500,
  lineHeight: 1.2,
  letterSpacing: "-0.01em",
  textWrap: "balance",
});
export const message = style({
  margin: "10px auto 24px",
  maxWidth: "34ch",
  fontSize: t.type.md,
  lineHeight: 1.55,
  color: t.ink.secondary,
  textWrap: "balance",
});
export const time = style({
  whiteSpace: "nowrap",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.goldBright,
});
export const actions = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: "12px",
  paddingBlockStart: "20px",
});
export const dismiss = style({
  minWidth: "120px",
});

const turn = keyframes({ to: { transform: "rotate(1turn)" } });
export const restartIcon = style({
  transformOrigin: "center",
  "@media": {
    [standardMotion]: {
      selectors: {
        "button:enabled:is(:hover, :focus-visible) &": {
          animation: `${turn} ${motionLanguage.duration.scene}s ${cssEase(motionLanguage.ease.arrive)}`,
        },
      },
    },
  },
});

export const offline = style({
  position: "fixed",
  zIndex: 10,
  insetInline: "12px",
  marginInline: "auto",
  width: "fit-content",
  maxWidth: "calc(100% - 24px)",
  bottom: "calc(106PX + env(safe-area-inset-bottom, 0px))",
  padding: "12px 16px",
  textAlign: "center",
  border: `1px solid ${t.glass.border}`,
  borderRadius: t.radius.md,
  color: t.ink.primary,
  background: t.glass.elevated,
  boxShadow: t.shadow.panel,
  font: `500 ${t.type.sm}/1.5 ${t.font.face}`,
  pointerEvents: "none",
  "@media": {
    "(orientation: landscape)": {
      bottom: "calc(20PX + env(safe-area-inset-bottom, 0px))",
    },
  },
});
