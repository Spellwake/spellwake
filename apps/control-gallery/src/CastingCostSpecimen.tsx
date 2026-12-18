import { ManaCost } from "@spellwake/ui";
import { references, type View } from "./references";
import type { ControlUse } from "./UsageMap";
import paymentRed from "../../../assets/ui-review/open-play/approved-screens/implementation/shared-controls-batch-15/red-payment.png?inline";

export const castingCostUses: ControlUse[] = [
  {
    id: "cast-payment",
    mapSection: "component",
    name: "Mana cost",
    description: "Lightning Bolt asks for one red mana.",
    screens: ["BC04:cost", "BC09:cost"],
  },
];
const redCost = [{ name: "one red mana", src: paymentRed }];

export function CastingCostSpecimen({ view }: { view: View }) {
  const [, , width, height] = references[view].crop;
  return (
    <div className="popup-stage">
      <div
        className="popup-scene casting-cost-scene"
        style={{ width, height }}
        data-specimen
      >
        <div className="bolt-cost">
          <ManaCost label="Pay" size="payment" symbols={redCost} />
        </div>
      </div>
    </div>
  );
}
