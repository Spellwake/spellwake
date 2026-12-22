import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

const phone = ':root[data-device="phone"] &';
const compact = ':root[data-shell="compact"] &';
const wide = ':root:not([data-shell="compact"]) &';

/** Option A: Celestial Brass Astrolabe Medallions along the Collection shelf. */
export const strip = style({
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "12px",
  position: "relative",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    '&[data-place="edge"]': {
      position: "absolute",
      left: "50%",
      bottom: 0,
      transform: "translateX(-50%)",
      zIndex: 3,
      width: "max-content",
      maxWidth: "calc(100% - 32px)",
      padding: "24px 40px 26px",
      pointerEvents: "none",
    },
    '&[data-place="edge"]::before': {
      content: '""',
      position: "absolute",
      inset: "-18px -36px 0 -36px",
      zIndex: -1,
      pointerEvents: "none",
      backdropFilter: "blur(16px) saturate(1.06)",
      WebkitBackdropFilter: "blur(16px) saturate(1.06)",
      WebkitMaskImage:
        "radial-gradient(64% 88% at 50% 62%, #000 46%, rgba(0, 0, 0, 0.6) 68%, transparent 100%)",
      maskImage:
        "radial-gradient(64% 88% at 50% 62%, #000 46%, rgba(0, 0, 0, 0.6) 68%, transparent 100%)",
    },
    [`${compact}[data-place="edge"]`]: { display: "none" },
    '&[data-place="list"]': { margin: "8px 0 150px" },
    [`${wide}[data-place="list"]`]: { display: "none" },
    [phone]: { alignItems: "stretch" },
  },
});

export const header = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  width: "100%",
  maxWidth: "560px",
  marginBottom: "6px",
});

export const headerRule = style({
  flex: "1 1 48px",
  height: "1px",
  background:
    "linear-gradient(90deg, transparent 0%, rgba(215, 183, 124, 0.34) 50%, transparent 100%)",
});

export const heading = style({
  fontFamily: t.font.display,
  fontSize: t.type.xs,
  fontWeight: 500,
  letterSpacing: "0.24em",
  textTransform: "uppercase",
  color: "rgba(238, 219, 178, 0.86)",
  whiteSpace: "nowrap",
});

export const railWrap = style({
  position: "relative",
  width: "100%",
  display: "flex",
  justifyContent: "center",
  alignItems: "center",
});

export const list = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "center",
  gap: "20px",
  margin: 0,
  padding: "6px 8px 20px",
  listStyle: "none",
  pointerEvents: "auto",
  selectors: {
    [phone]: {
      flexWrap: "nowrap",
      justifyContent: "flex-start",
      overflowX: "auto",
      scrollSnapType: "x mandatory",
      scrollbarWidth: "none",
      marginInline: "-16px",
      paddingInline: "16px",
      gap: "16px",
    },
  },
});

export const medallion = style({
  position: "relative",
  flexShrink: 0,
  selectors: {
    '&[aria-busy="true"]:not([data-phoenix])': { opacity: 0.55 },
    [phone]: { scrollSnapAlign: "start" },
  },
});

export const crest = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "5px",
  height: "22px",
  flexShrink: 0,
});

export const manaPip = style({
  width: "20px",
  height: "20px",
  borderRadius: "50%",
  boxShadow: "0 1px 4px rgba(0, 0, 0, 0.65)",
});

export const crestGlyph = style({
  width: "19px",
  height: "19px",
  color: "currentColor",
  strokeWidth: 1.7,
});

export const notice = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  lineHeight: 1.25,
  color: t.color.gold,
  textAlign: "center",
});
