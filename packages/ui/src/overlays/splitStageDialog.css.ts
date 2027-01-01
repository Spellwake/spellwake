import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t, splitStageTokens as stage } from "../controls.css";
import { dividerTokens } from "../divider-tokens";
import { standardMotion } from "../control-motion";

const compact = ':root[data-shell="compact"] &';

/**
 * Shared Two-Tone Split Stage dialog shell for @spellwake/ui:
 * - Left showcase chamber: deep charcoal-gray (#10131a) with optional blurred
 *   artwork backdrop + vignette (matching Account & Market).
 * - Right controls pane: lighter smoked-obsidian (#191d27) separated by 1px hairline.
 * - Locked desktop shell (min(760px, 90vw) × 548px) so multi-step flows never shift size.
 */
export const dialog = style({
  width: "min(760px, 90vw)",
  minWidth: "680px",
  backgroundColor: stage.shellBg,
  background: stage.shellBg,
  backdropFilter: "none",
  WebkitBackdropFilter: "none",
  border: `1px solid ${stage.shellBorder}`,
  borderRadius: stage.shellRadius,
  boxShadow: stage.shellShadow,
  padding: 0,
  selectors: {
    "&&": {
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    [compact]: { width: "min(460px, calc(100% - 24px))", minWidth: 0 },
    '&&[data-presentation="drawer"]': {
      width: "100%",
      minWidth: 0,
      borderRadius: "20px 20px 0 0",
    },
  },
});

globalStyle(`${dialog} [data-dialog-body]`, {
  padding: 0,
  overflow: "hidden",
});

globalStyle(`:root[data-shell="compact"] ${dialog} [data-dialog-body]`, {
  overflowY: "auto",
  overscrollBehavior: "contain",
});

export const grid = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 44%) minmax(0, 56%)",
  height: "548px",
  minHeight: "548px",
  selectors: {
    [compact]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      height: "auto",
      minHeight: "auto",
    },
  },
});

export const showcase = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  padding: "28px 22px",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  overflow: "hidden",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      zIndex: 5,
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
    [compact]: {
      padding: "20px",
      minHeight: "220px",
    },
    [`${compact}::after`]: {
      top: "auto",
      bottom: 0,
      left: "4px",
      right: "4px",
      width: "auto",
      height: "1px",
      background: dividerTokens.cutX,
    },
  },
});

export const backdrop = style({
  position: "absolute",
  inset: 0,
  zIndex: 0,
  overflow: "hidden",
  pointerEvents: "none",
});

export const backdropImage = style({
  position: "absolute",
  zIndex: 0,
  inset: "-8%",
  width: "116%",
  height: "116%",
  objectFit: "cover",
  objectPosition: "50% 36%",
  opacity: 0.52,
  filter: "blur(3px) saturate(0.92) brightness(0.68)",
  transform: "scale(1.04)",
  userSelect: "none",
  "@media": {
    [standardMotion]: {
      transition: "opacity 280ms cubic-bezier(0.22, 1, 0.36, 1)",
    },
  },
});

export const backdropVignette = style({
  position: "absolute",
  zIndex: 1,
  inset: 0,
  background: [
    "radial-gradient(circle at 50% 38%, rgba(10, 14, 22, 0.12) 0%, rgba(7, 10, 16, 0.72) 66%, rgba(6, 9, 14, 0.94) 100%)",
    "linear-gradient(180deg, rgba(8, 12, 18, 0.44) 0%, rgba(8, 12, 18, 0.18) 38%, rgba(7, 10, 16, 0.86) 80%, rgba(6, 9, 14, 0.96) 100%)",
  ].join(", "),
  boxShadow: "inset 0 0 0 1px rgba(248, 234, 204, 0.06)",
});

export const glow = style({
  position: "absolute",
  zIndex: 1,
  width: "280px",
  height: "340px",
  borderRadius: "50%",
  background:
    "radial-gradient(ellipse at center, rgba(215, 183, 124, 0.16) 0%, rgba(168, 86, 62, 0.07) 42%, rgba(168, 86, 62, 0.02) 66%, transparent 82%)",
  pointerEvents: "none",
});

export const badge = style({
  position: "absolute",
  top: "14px",
  right: "14px",
  zIndex: 4,
  selectors: {
    [compact]: {
      left: "14px",
      right: "auto",
    },
  },
});

export const stageContent = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  minHeight: "332px",
  selectors: {
    [compact]: { height: "auto", minHeight: "196px" },
  },
});

export const controls = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  padding: "26px 26px 20px",
  backgroundColor: stage.controlsBg,
  minWidth: 0,
  minHeight: 0,
  fontFamily: t.font.face,
});

globalStyle(`${dialog} button`, {
  userSelect: "none",
  WebkitUserSelect: "none",
});
