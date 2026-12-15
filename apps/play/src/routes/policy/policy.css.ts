import { style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const arrive = cssEase(m.ease.arrive);

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/* Standalone public route (/privacy, /terms, /policy) --------------------- */

export const pageScene = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  padding:
    "max(20px, env(safe-area-inset-top, 0px)) max(16px, env(safe-area-inset-right, 0px)) max(20px, env(safe-area-inset-bottom, 0px)) max(16px, env(safe-area-inset-left, 0px))",
});

export const pageFrame = style({
  width: "min(1040px, 100%)",
  height: "min(760px, 100%)",
  display: "flex",
  flexDirection: "column",
  gap: "12px",
});

export const pageTopBar = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-start",
});

export const pageBackLink = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  padding: "6px 10px",
  borderRadius: t.radius.md,
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  textDecoration: "none",
  selectors: {
    "&:hover": {
      color: t.ink.primary,
      backgroundColor: t.glass.control,
    },
    "&:focus-visible": focus,
  },
  "@media": {
    [standardMotion]: {
      transition: `color 140ms ${arrive}, background-color 140ms ${arrive}`,
    },
  },
});

export const pageShell = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  borderRadius: stage.shellRadius,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.shellBg,
  background: stage.shellBg,
  boxShadow: stage.shellShadow,
});
