import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { touch } from "../../components/shell/glass.css";
import * as entry from "./entry.css";

export const entryLinks = style({
  display: "grid",
  justifyItems: "center",
});

// The desktop display scale can shrink labels below 10 CSS pixels on phones.
// Set floors for touch screens while preserving larger reader type preferences.
function touchType(selector: string, minimum: number, size: string) {
  globalStyle(selector, {
    "@media": {
      [touch]: { fontSize: `max(${minimum}PX, ${size})` },
    },
  });
}

// Leave the fixed artwork credit its own strip, even as the legal copy scrolls.
globalStyle(entry.scene, {
  "@media": {
    [touch]: {
      marginBottom: "calc(26PX + env(safe-area-inset-bottom, 0px))",
      paddingBottom: "12PX",
      overscrollBehavior: "contain",
    },
  },
});
touchType(`${entry.card} label`, 13, t.type.sm);
touchType(`${entry.card} ${entry.title}`, 21, t.type.xl);
touchType(`${entry.card} [role="group"] button, ${entry.card} ${entry.submit}`, 14, t.type.sm);
touchType(`${entry.card} ${entry.lede}, ${entryLinks} ${entry.link}`, 13, t.type.sm);
touchType(`${entry.card} ${entry.consentNote}, ${entry.fanContentNotice}`, 11, t.type.xs);
globalStyle(`${entry.card} ${entry.lede}`, {
  "@media": { [touch]: { textWrap: "balance" } },
});
