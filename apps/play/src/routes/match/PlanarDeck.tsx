import { useState } from "react";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import { ActionButton, Dialog } from "@spellwake/ui";
import { PlanarDie, PlanarDieInspector } from "./PlanarDie";
import { RulesText } from "./DecisionStage";
import * as s from "./planar-deck.css";

const outcomes = { blank: "Blank", chaos: "Chaos", planeswalk: "Planeswalk" };

// Scryfall stores the landscape card rotated left in a portrait scan.
function PlaneScan({ url, name, onError }: { url: string; name: string; onError: () => void }) {
  return (
    <span className={s.scan}>
      <img className={s.image} src={url} alt={name} onError={onError} />
    </span>
  );
}

export function PlanarDeck({
  snapshot, artFor, fast, enabled, onRoll, open, setOpen,
}: {
  snapshot: PlayerSnapshot;
  artFor: (object: PlayerObject) => string | undefined;
  fast: boolean;
  enabled: boolean;
  onRoll: () => Promise<void>;
  open: boolean;
  setOpen: (open: boolean) => void;
}) {
  const [rolling, setRolling] = useState(false);
  const [failed, setFailed] = useState<ReadonlySet<string>>(new Set());
  const game = snapshot.planechase;
  if (!game) return null;
  const command = snapshot.zones.find((zone) => zone.zoneType === "command");
  const planes = snapshot.visibleObjects.flatMap((object) => {
    if (object.faceDown || object.zone !== command?.handle || object.identity.kind !== "known") return [];
    const face = object.identity.characteristics;
    if (!/^(Plane|Phenomenon)\b/i.test(face.typeLine)) return [];
    const url = artFor(object);
    const scan = url && !failed.has(url) ? (
      <PlaneScan key={url} url={url} name={face.name}
        onError={() => setFailed((previous) => new Set(previous).add(url))} />
    ) : null;
    return [{ ...face, scan }];
  });
  if (!planes.length) return null;
  const cost = game.nextRollCost;
  const rollLabel = cost ? `Roll · ${cost} mana` : "Roll free";
  const canRoll = enabled && game.canRoll;
  return (
    <div className={s.panel}>
      <button type="button" className={s.plane} onClick={() => setOpen(true)}
        data-scan={!!planes[0]?.scan}
        aria-label={`Inspect ${planes.map((p) => p.name).join(", ")} and planar die`}
        aria-haspopup="dialog" title="Inspect active plane and planar die">
        {planes[0]?.scan && <span className={s.thumbnail}>{planes[0].scan}</span>}
        <PlanarDie outcome={game.lastRoll} roll={cost} fast={fast} />
        <span className={s.label}>
          <span className={s.name}>{planes.map((plane) => plane.name).join(" · ")}</span>
          <span className={s.status} role="status">
            {game.lastRoll ? outcomes[game.lastRoll] : "Planechase"}
          </span>
        </span>
      </button>
      <ActionButton
        treatment="compact-form"
        disabled={!canRoll} pending={rolling} aria-label={rollLabel}
        title={canRoll ? "Roll the planar die" : cost ? `Float ${cost} mana during your main phase with an empty stack` : "Roll during your main phase with an empty stack"}
        onClick={async () => {
          setRolling(true);
          try {
            await onRoll();
          } finally {
            setRolling(false);
          }
        }}>
        {cost ? <span>Roll <RulesText text={`{${cost}}`} /></span> : rollLabel}
      </ActionButton>
      {open && (
        <Dialog open title="Planechase" className={s.inspector} onClose={() => setOpen(false)}>
          {planes.map((plane) => (
            <div key={plane.name} className={s.details}>
              {plane.scan}
              <details open={!plane.scan}>
                <summary>{plane.scan ? "Oracle text" : plane.name}</summary>
                <div className={s.status}>{plane.typeLine}</div>
                <RulesText text={plane.rulesText} />
              </details>
            </div>
          ))}
          <div className={s.footer}>
            <PlanarDieInspector outcome={game.lastRoll} roll={cost} />
            <div className={s.hint}>
              <strong>{game.deckSize} cards in the planar deck</strong>
              {game.lastRoll && <span>Last roll · {outcomes[game.lastRoll]}</span>}
              <span>Roll during your main phase with an empty stack.</span>
              <span>{cost ? `Float ${cost} mana for the next roll.` : "The first roll each turn is free."}</span>
            </div>
          </div>
        </Dialog>
      )}
    </div>
  );
}
