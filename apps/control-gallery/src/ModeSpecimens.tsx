import { OriginalCardFace, type CardImage, type PrintedRegion } from "@spellwake/ui";
import abradeSrc from "../../../assets/ui-review/open-play/in-game/arena-reference/abrade-existing-card.jpg?inline";
import crypticSrc from "../../../assets/ui-review/open-play/in-game/arena-reference/cryptic-command-existing-card.jpg?inline";
import { references, type View } from "./references";

const abrade: CardImage = {
  name: "Abrade",
  src: abradeSrc,
  width: 488,
  height: 680,
};
const cryptic: CardImage = {
  name: "Cryptic Command",
  src: crypticSrc,
  width: 488,
  height: 680,
};
interface HighlightMode {
  id: string;
  region: PrintedRegion;
}
function printed(id: string, top: number, bottom: number): HighlightMode {
  return {
    id,
    region: { x: 37, y: top, width: 414, height: bottom - top },
  };
}
const damage = printed("damage", 449, 497);
const destroy = printed("destroy", 497, 526);
const returnMode = printed("return", 487, 540);
const drawMode = printed("draw", 593, 622);

const sources = {
  "MC04:face": {
    image: abrade,
    width: 215,
    modes: [damage],
    tone: "available",
  },
  "MC05:face": {
    image: abrade,
    width: 244,
    modes: [destroy],
    tone: "available",
  },
  "MM06:face": {
    image: cryptic,
    width: 324,
    modes: [returnMode, drawMode],
    tone: "selected",
  },
} as const;

export default function ModeSpecimen({ view }: { view: View }) {
  const src = Object.hasOwn(sources, view)
    ? sources[view as keyof typeof sources]
    : sources["MC04:face"];
  const [, , width, height] = references[view].crop;
  return (
    <div className="popup-stage">
      <div
        id="mode-preview"
        tabIndex={-1}
        role="group"
        aria-label={references[view].state}
        className="popup-scene mode-scene"
        data-source={true}
        style={{ width, height }}
      >
        <div style={{ width: src.width }}>
          <OriginalCardFace
            image={src.image}
            highlights={src.modes.map((m) => ({
              id: m.id,
              region: m.region,
              tone: src.tone,
            }))}
          />
        </div>
      </div>
    </div>
  );
}
