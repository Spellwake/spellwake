import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { cssEase, motionLanguage, standardMotion } from "@spellwake/ui/motion";
import {
  controlTokens as t,
  dividerBottom,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

const short = "(min-width: 601px) and (max-height: 470px)";
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

/** The Play dialog's two tones: the mark in its dark chamber, then the choice. */
export const dialog = style({
  selectors: {
    "&&": {
      background: stage.shellBg,
      borderColor: stage.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
    '&&[data-size="compact"]': { width: "min(460px, 92vw)" },
  },
});
globalStyle(`${dialog} > [data-dialog-body]`, { padding: 0 });

export const content = style({
  textAlign: "center",
  fontFamily: t.font.face,
});
export const chamber = style([
  dividerBottom,
  {
    display: "grid",
    justifyItems: "center",
    gap: "18px",
    padding: "36px 28px 28px",
    background: `radial-gradient(ellipse 46% 64% at 50% 42%, ${tint(t.ink.gold, 15)}, ${tint(t.ink.gold, 4)} 56%, transparent), ${stage.showcaseFallbackBg}`,
    "@media": { [short]: { gap: "12px", padding: "22px 28px 20px" } },
  },
]);
export const mark = style({
  width: "76px",
  height: "76px",
  "@media": { [short]: { width: "56px", height: "56px" } },
});
export const heading = style({
  fontFamily: t.font.display,
  fontSize: t.type.display,
  fontWeight: 500,
  lineHeight: 1.2,
  letterSpacing: "-0.01em",
  textWrap: "balance",
  color: t.ink.primary,
});
export const controls = style({
  display: "grid",
  gap: "24px",
  padding: "24px 28px 28px",
  background: stage.controlsBg,
  "@media": { [short]: { gap: "18px", padding: "18px 28px 22px" } },
});
export const message = style({
  margin: "0 auto",
  maxWidth: "38ch",
  fontSize: t.type.md,
  lineHeight: 1.5,
  color: t.ink.secondary,
  textWrap: "balance",
});
export const time = style({
  whiteSpace: "nowrap",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.goldBright,
});
export const actions = style({ display: "flex", gap: "10px" });
/** The primary takes the room its alternative leaves. */
export const primaryAction = style({ flex: "1 1 auto" });
export const secondaryAction = style({ flex: "0 1 auto", minWidth: "116px" });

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
