import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlMotion, standardMotion } from "@spellwake/ui/motion";
import * as fan from "./card-overlays.css";
import * as decision from "./decision-stage.css";
import * as end from "./game-end.css";
import * as hud from "./match-hud.css";
import * as table from "./match-table.css";
import * as page from "./match.css";
import * as permanent from "./permanent-actions.css";

// The board can be mounted behind the loader or dice for several seconds.
// Start the HUD entrances on reveal, without transforming the WebGL stage
// or changing the containing block for fixed menus and pointer targets.
export const live = style({ display: "contents" });
const scope = `${live}[data-table-ready="true"]`;
const fade = keyframes({ from: { opacity: 0 } });
const rise = keyframes({ from: { opacity: 0, translate: "0 14px" } });
const nudge = keyframes({ from: { opacity: 0, translate: "0 5px" } });
const ease = `cubic-bezier(${controlMotion.ease.join(",")})`;

// Individual translate leaves the positioning transforms of centered and
// camera-projected elements intact. Release all styles on completion.
function enter(selectors: string[], frames: string, duration: number, delay = 0) {
  globalStyle(selectors.map(selector => `${scope} ${selector}`).join(", "), {
    "@media": {
      [standardMotion]: { animation: `${frames} ${duration}ms ${ease} ${delay}ms backwards` },
    },
  });
}

enter(['[data-frame="hud-players"]'], rise, 300);
enter(['[data-frame="hud-leading"]', '[data-frame="hud-trailing"]'], nudge, 240, 45);
enter([hud.bottomHudDock, hud.bottomHudStatus, page.zonePill, fan.returnSeatWrap], nudge, 180);
enter([hud.primaryActionBtn, hud.skipBtn, hud.waitActionLabel], rise, 220);
enter([hud.stackPreview, table.hoverFace, table.pill, table.damageList], fade, 120);
enter([permanent.wheel, page.decisionCard, page.damageHeader], nudge, 180);

// Modal chrome fades in place. The title, choices and actions settle in
// reading order without animating each card or replaying on selection.
enter(['dialog[data-decision-stage][open]', `${fan.fanBackdrop}[open]::backdrop`], fade, 180);
globalStyle(`${scope} dialog[data-decision-stage]::before, ${scope} ${decision.content}`, {
  "@media": {
    [standardMotion]: { transition: "opacity 160ms ease-out, visibility 160ms" },
  },
});
const visible = `${decision.content}[aria-hidden="false"]`;
enter([`${visible} ${decision.heading}`, fan.pileHeader, fan.fanTitle, fan.fanClose], rise, 240);
enter([`dialog[data-decision-stage][open] ${decision.peek}`], nudge, 180, 45);
enter([`${visible} ${decision.comparison}`, fan.fanStage, fan.fanEmpty, fan.fanAbility], rise, 270, 35);
enter([`${visible} ${decision.actions}`, fan.fanScrubWrap], rise, 240, 70);
enter([end.panel, end.band], rise, 340);
enter([end.bandActions], nudge, 240, 90);
