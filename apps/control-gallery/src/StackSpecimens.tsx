import { useState } from "react";
import { ActionButton, EmptyState } from "@spellwake/ui";
import { originalUrl, references, type View } from "./references";

const empty = "AS06:stack";

interface StackControlItem {
  readonly id: string;
  readonly name: string;
  readonly kind: "Spell" | "Triggered ability";
  readonly controller: string;
  readonly summary: string;
}

const SAMPLE_ITEMS: Record<string, readonly StackControlItem[]> = {
  "AS06:stack": [],
  "AS08:stack": [
    {
      id: "bolt-1",
      name: "Lightning Bolt",
      kind: "Spell",
      controller: "Alex",
      summary: "Targets You · 3 damage",
    },
  ],
  "AS07:stack": [
    {
      id: "bolt-1",
      name: "Lightning Bolt",
      kind: "Spell",
      controller: "Alex",
      summary: "Targets You · 3 damage",
    },
    {
      id: "warden",
      name: "Soul Warden",
      kind: "Triggered ability",
      controller: "Sam",
      summary: "Gain 1 life.",
    },
  ],
  "AS07:long-trigger": [
    {
      id: "bolt-1",
      name: "Lightning Bolt",
      kind: "Spell",
      controller: "Alex",
      summary: "Targets You · 3 damage",
    },
    {
      id: "primordial",
      name: "Diluvian Primordial",
      kind: "Triggered ability",
      controller: "Sam",
      summary:
        "Cast up to one target instant or sorcery from each opponent's graveyard without paying its mana cost.",
    },
  ],
  default: [
    {
      id: "bolt-1",
      name: "Lightning Bolt",
      kind: "Spell",
      controller: "Alex",
      summary: "Targets You · 3 damage",
    },
    {
      id: "counter",
      name: "Counterspell",
      kind: "Spell",
      controller: "Morgan",
      summary: "Targets Lightning Bolt",
    },
  ],
};

export default function StackSpecimen({ view }: { view: View }) {
  const items = SAMPLE_ITEMS[view] ?? SAMPLE_ITEMS.default!;
  const [selectedId, setSelectedId] = useState<string | null>(
    items[items.length - 1]?.id ?? null,
  );
  const [left, top, width, height] = references[view].crop;

  return (
    <div className="popup-stage">
      <div
        className="popup-scene stack-scene"
        data-specimen
        style={{ width, height }}
      >
        <div
          className="stack-context"
          aria-hidden
          style={{
            width: 1584,
            height: 993,
            left: -left,
            top: -top,
            backgroundImage: `url("${originalUrl(empty)}")`,
          }}
        />
        <div
          style={{
            position: "relative",
            zIndex: 1,
            display: "flex",
            flexDirection: "column",
            gap: 10,
            padding: 16,
            maxWidth: Math.max(240, width - 32),
          }}
        >
          {items.length === 0 ? (
            <EmptyState treatment="contained" title="Stack empty" />
          ) : (
            items.map((item) => {
              const isSelected = selectedId === item.id;
              return (
                <ActionButton
                  key={item.id}
                  treatment="compact-form"
                  emphasis={isSelected ? "primary" : "neutral"}
                  onClick={() => setSelectedId(item.id)}
                >
                  {item.name} · {item.kind} ({item.controller})
                </ActionButton>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
