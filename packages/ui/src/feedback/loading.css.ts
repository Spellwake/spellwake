import { keyframes, style } from "@vanilla-extract/css";
import { standardMotion } from "../control-motion";

const shimmer = keyframes({
  "0%": { backgroundPosition: "200% 0" },
  "100%": { backgroundPosition: "-200% 0" },
});

export const status = style({ position: "relative" });

export const srOnly = style({
  position: "absolute",
  width: 1,
  height: 1,
  padding: 0,
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
});

export const shape = style({
  boxSizing: "border-box",
  display: "block",
  flex: "none",
  borderRadius: 8,
  border: "1px solid rgba(255, 244, 214, 0.08)",
  background:
    "linear-gradient(110deg, rgba(18, 24, 35, 0.86) 28%, rgba(232, 206, 152, 0.14) 48%, rgba(248, 234, 204, 0.20) 52%, rgba(232, 206, 152, 0.14) 56%, rgba(18, 24, 35, 0.86) 74%)",
  backgroundSize: "240% 100%",
  backdropFilter: "blur(12px)",
  WebkitBackdropFilter: "blur(12px)",
  boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.08)",
  "@media": {
    [standardMotion]: {
      animation: `${shimmer} 1.45s ease-in-out infinite`,
    },
  },
  selectors: {
    '&[data-tone="bright"]': {
      background:
        "linear-gradient(110deg, rgba(215, 183, 124, 0.22), rgba(244, 223, 166, 0.14) 55%, rgba(215, 183, 124, 0.22))",
      borderColor: "rgba(215, 183, 124, 0.28)",
    },
    '&[data-shape="portrait"]': {
      borderRadius: "50%",
      border: "1.5px solid rgba(215, 183, 124, 0.55)",
      background:
        "linear-gradient(135deg, rgba(22, 28, 40, 0.65), rgba(12, 16, 24, 0.72))",
      boxShadow: "0 4px 12px rgba(0, 0, 0, 0.4)",
    },
    '&[data-shape="emblem"]': {
      borderRadius: 0,
      border: 0,
      clipPath: "polygon(50% 0, 100% 50%, 50% 100%, 0 50%)",
      background:
        "linear-gradient(135deg, rgba(215, 183, 124, 0.32), rgba(22, 28, 40, 0.65) 55%, rgba(215, 183, 124, 0.22))",
    },
  },
});
