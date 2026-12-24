import { useState } from "react";
import { ActionButton, Divider } from "@spellwake/ui";
import { references, type View } from "./references";

interface ModeExample {
  readonly cardName: string;
  readonly modes: readonly { readonly id: string; readonly label: string }[];
  readonly initialSelected: readonly string[];
}

const examples: Record<string, ModeExample> = {
  "MC04:face": {
    cardName: "Abrade",
    modes: [
      { id: "damage", label: "Deal 3 damage to target creature" },
      { id: "destroy", label: "Destroy target artifact" },
    ],
    initialSelected: ["damage"],
  },
  "MC05:face": {
    cardName: "Abrade",
    modes: [
      { id: "damage", label: "Deal 3 damage to target creature" },
      { id: "destroy", label: "Destroy target artifact" },
    ],
    initialSelected: ["destroy"],
  },
  "MM06:face": {
    cardName: "Cryptic Command",
    modes: [
      { id: "counter", label: "Counter target spell" },
      { id: "return", label: "Return target permanent to its owner's hand" },
      { id: "tap", label: "Tap all creatures your opponents control" },
      { id: "draw", label: "Draw a card" },
    ],
    initialSelected: ["return", "draw"],
  },
};

export default function ModeSpecimen({ view }: { view: View }) {
  const example = Object.hasOwn(examples, view)
    ? examples[view]!
    : examples["MC04:face"]!;
  const [selected, setSelected] = useState<readonly string[]>(
    example.initialSelected,
  );
  const [, , width, height] = references[view].crop;

  const toggleMode = (id: string) => {
    setSelected((prev) =>
      prev.includes(id) ? prev.filter((item) => item !== id) : [...prev, id],
    );
  };

  return (
    <div className="popup-stage">
      <div
        id="mode-preview"
        tabIndex={-1}
        role="group"
        aria-label={references[view].state}
        className="popup-scene mode-scene"
        data-source={true}
        style={{
          width,
          height,
          padding: 16,
          display: "flex",
          flexDirection: "column",
          gap: 10,
        }}
      >
        <strong>{example.cardName}</strong>
        <Divider />
        <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
          {example.modes.map((mode) => (
            <ActionButton
              key={mode.id}
              treatment="compact-form"
              emphasis={selected.includes(mode.id) ? "primary" : "neutral"}
              onClick={() => toggleMode(mode.id)}
            >
              {mode.label}
            </ActionButton>
          ))}
        </div>
      </div>
    </div>
  );
}
