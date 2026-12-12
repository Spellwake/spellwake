import { useEffect, useMemo, useState, type ReactElement } from "react";
import {
  playerTargetKey,
  type PlayerObject,
  type PlayerSnapshot,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import { ActionButton } from "@spellwake/ui";
import {
  buildActivateEmblemAction,
  buildActivateLoyaltyXAction,
  buildActivatePermanentTargetsAction,
  buildActivateTargetedAbilityAction,
  buildActivateUntargetedXAction,
  buildActivateWithCostObjectsAction,
  buildActivateWithCreaturesAction,
  buildCycleAction,
  buildNinjutsuAction,
  buildPlayLandAction,
  buildPlayLandWithEntryColorAction,
  buildPlayLandWithEntryRevealAction,
  type EntryManaColor,
} from "../../match/action-wiring";
import type { MatchActionCommand } from "../../match/match-sources";
import * as s from "./action-sheet.css";

export type ActionSheetRequest =
  | {
      kind: "target";
      object: PlayerObject;
      ability: PlayerObject["abilities"][number];
      multi: boolean;
    }
  | {
      kind: "untargeted-x";
      object: PlayerObject;
      ability: PlayerObject["abilities"][number];
    }
  | {
      kind: "cycle-x";
      object: PlayerObject;
      ability: PlayerObject["abilities"][number];
    }
  | {
      kind: "loyalty-x";
      object: PlayerObject;
      ability: PlayerObject["abilities"][number];
    }
  | {
      kind: "creatures";
      object: PlayerObject;
      ability: PlayerObject["abilities"][number];
      actionLabel: string;
    }
  | {
      kind: "cost-objects";
      object: PlayerObject;
      ability: PlayerObject["abilities"][number];
      needsTarget: boolean;
    }
  | {
      kind: "ninjutsu";
      object: PlayerObject;
      ability: PlayerObject["abilities"][number];
    }
  | {
      kind: "emblem";
      emblemIndex: number;
      label: string;
    }
  | {
      kind: "land-entry-color";
      object: PlayerObject;
    }
  | {
      kind: "land-entry-reveal";
      object: PlayerObject;
    };

const ENTRY_COLORS: readonly { color: EntryManaColor; label: string }[] = [
  { color: "white", label: "White (W)" },
  { color: "blue", label: "Blue (U)" },
  { color: "black", label: "Black (B)" },
  { color: "red", label: "Red (R)" },
  { color: "green", label: "Green (G)" },
];

function cardTitle(object: PlayerObject): string {
  return object.identity.kind === "known"
    ? object.identity.characteristics.name
    : "Face-down card";
}

function describeTarget(
  target: PlayerTarget,
  objectByHandle: ReadonlyMap<string, PlayerObject>,
  seatNames: ReadonlyMap<string, string>,
  stackLabelByHandle: ReadonlyMap<string, string>,
  graveyardHandles: ReadonlySet<string>,
): string {
  if (target.kind === "seat") return seatNames.get(target.seatId) ?? "";
  if (target.kind === "stack") {
    return stackLabelByHandle.get(target.handle) ?? "Stack spell";
  }
  const obj = objectByHandle.get(target.handle);
  if (!obj) return target.handle;
  const name = cardTitle(obj);
  const owner = seatNames.get(obj.controllerSeatId ?? obj.ownerSeatId);
  const ownerNote = owner && owner !== "You" ? owner : null;
  const zoneNote = graveyardHandles.has(obj.handle) ? "Graveyard" : null;
  const suffix = [ownerNote, zoneNote].filter(Boolean).join(" · ");
  return suffix ? `${name} (${suffix})` : name;
}

/**
 * Quiet, restrained Obsidian Glass parameter sheet for activated abilities,
 * emblems, and land entry choices that require targets, X values, cost objects,
 * or entry selections.
 */
export function ActionSheet({
  request,
  snapshot,
  seatNames,
  pending,
  onSubmit,
  onClose,
}: {
  request: ActionSheetRequest | null;
  snapshot: PlayerSnapshot;
  seatNames: ReadonlyMap<string, string>;
  pending: boolean;
  onSubmit: (action: MatchActionCommand) => void;
  onClose: () => void;
}): ReactElement | null {
  const [chosenX, setChosenX] = useState(0);
  const [selectedTargets, setSelectedTargets] = useState<PlayerTarget[]>([]);
  const [selectedHandles, setSelectedHandles] = useState<string[]>([]);
  const [selectedColor, setSelectedColor] = useState<EntryManaColor>("white");

  useEffect(() => {
    setChosenX(0);
    setSelectedTargets([]);
    setSelectedHandles([]);
    setSelectedColor("white");
  }, [request]);

  useEffect(() => {
    if (!request) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [request, onClose]);

  const objectByHandle = useMemo(
    () => new Map(snapshot.visibleObjects.map((o) => [o.handle, o] as const)),
    [snapshot.visibleObjects],
  );
  const stackLabelByHandle = useMemo(
    () => new Map(snapshot.stack.map((e) => [e.handle, e.label] as const)),
    [snapshot.stack],
  );

  const zoneObjects = useMemo(() => {
    const byType = (type: string, ownerSeatId: string | null): PlayerObject[] => {
      const zone = snapshot.zones.find(
        (z) => z.zoneType === type && z.ownerSeatId === ownerSeatId,
      );
      if (!zone || zone.visibility === "hidden") return [];
      return zone.objects
        .map((h) => objectByHandle.get(h))
        .filter((o): o is PlayerObject => Boolean(o));
    };
    const battlefield = byType("battlefield", null);
    const myBattlefield = battlefield.filter(
      (o) => (o.controllerSeatId ?? o.ownerSeatId) === snapshot.viewerSeatId,
    );
    const myCreatures = myBattlefield.filter((o) =>
      o.publicProperties?.cardTypes.includes("creature"),
    );
    const myHand = byType("hand", snapshot.viewerSeatId);
    const myGraveyard = byType("graveyard", snapshot.viewerSeatId);
    const allGraveyards: PlayerObject[] = [];
    for (const zone of snapshot.zones) {
      if (zone.zoneType !== "graveyard" || zone.visibility === "hidden") {
        continue;
      }
      for (const handle of zone.objects) {
        const obj = objectByHandle.get(handle);
        if (obj) allGraveyards.push(obj);
      }
    }
    const graveyardHandles = new Set(allGraveyards.map((o) => o.handle));
    return {
      battlefield,
      myBattlefield,
      myCreatures,
      myHand,
      myGraveyard,
      allGraveyards,
      graveyardHandles,
    };
  }, [snapshot.zones, snapshot.viewerSeatId, objectByHandle]);

  const allTargets = useMemo((): PlayerTarget[] => {
    const list: PlayerTarget[] = [];
    for (const player of snapshot.players) {
      if (!player.eliminated) {
        list.push({ kind: "seat", seatId: player.seatId });
      }
    }
    for (const obj of zoneObjects.battlefield) {
      list.push({ kind: "object", handle: obj.handle });
    }
    for (const entry of snapshot.stack) {
      list.push({ kind: "stack", handle: entry.handle });
    }
    for (const obj of zoneObjects.allGraveyards) {
      list.push({ kind: "object", handle: obj.handle });
    }
    return list;
  }, [
    snapshot.players,
    snapshot.stack,
    zoneObjects.battlefield,
    zoneObjects.allGraveyards,
  ]);

  if (!request) return null;

  const toggleTarget = (target: PlayerTarget, multi: boolean) => {
    const key = playerTargetKey(target);
    setSelectedTargets((curr) => {
      if (curr.some((entry) => playerTargetKey(entry) === key)) {
        return curr.filter((entry) => playerTargetKey(entry) !== key);
      }
      return multi ? [...curr, target] : [target];
    });
  };

  const toggleHandle = (handle: string, multi: boolean) => {
    setSelectedHandles((curr) => {
      if (curr.includes(handle)) return curr.filter((h) => h !== handle);
      return multi ? [...curr, handle] : [handle];
    });
  };

  const submitAndClose = (action: MatchActionCommand) => {
    onSubmit(action);
    onClose();
  };

  let title = "Choose action";
  let subtitle = "";
  let canConfirm = false;
  let confirmLabel = "Confirm";
  let onConfirm: () => void = () => {};

  if (request.kind === "target") {
    title = cardTitle(request.object);
    subtitle = request.ability.label;
    canConfirm = selectedTargets.length > 0;
    confirmLabel = request.multi
      ? `Activate (${selectedTargets.length})`
      : "Activate";
    onConfirm = () => {
      if (selectedTargets.length === 0) return;
      if (request.multi) {
        submitAndClose(
          buildActivatePermanentTargetsAction(
            request.object.handle,
            request.ability.handle,
            selectedTargets,
          ),
        );
      } else {
        submitAndClose(
          buildActivateTargetedAbilityAction(
            request.object.handle,
            request.ability.handle,
            selectedTargets[0]!,
          ),
        );
      }
    };
  } else if (request.kind === "cycle-x") {
    title = cardTitle(request.object);
    subtitle = request.ability.label;
    canConfirm = chosenX >= 0;
    confirmLabel = `Cycle (X = ${chosenX})`;
    onConfirm = () =>
      submitAndClose(
        buildCycleAction(
          request.object.handle,
          request.ability.handle,
          chosenX,
        ),
      );
  } else if (request.kind === "untargeted-x") {
    title = cardTitle(request.object);
    subtitle = request.ability.label;
    canConfirm = chosenX >= 0;
    confirmLabel = `Activate (X = ${chosenX})`;
    onConfirm = () =>
      submitAndClose(
        buildActivateUntargetedXAction(
          request.object.handle,
          request.ability.handle,
          chosenX,
        ),
      );
  } else if (request.kind === "loyalty-x") {
    title = cardTitle(request.object);
    subtitle = request.ability.label;
    canConfirm = chosenX >= 0 && selectedTargets.length > 0;
    confirmLabel = `Activate (X = ${chosenX})`;
    onConfirm = () => {
      if (selectedTargets.length === 0) return;
      submitAndClose(
        buildActivateLoyaltyXAction(
          request.object.handle,
          request.ability.handle,
          selectedTargets[0]!,
          chosenX,
        ),
      );
    };
  } else if (request.kind === "creatures") {
    title = `${request.actionLabel} — ${cardTitle(request.object)}`;
    subtitle = request.ability.label;
    canConfirm = selectedHandles.length > 0;
    confirmLabel = `${request.actionLabel} (${selectedHandles.length})`;
    onConfirm = () =>
      submitAndClose(
        buildActivateWithCreaturesAction(
          request.object.handle,
          request.ability.handle,
          selectedHandles,
        ),
      );
  } else if (request.kind === "cost-objects") {
    title = cardTitle(request.object);
    subtitle = request.ability.label;
    canConfirm =
      selectedHandles.length > 0 &&
      (!request.needsTarget || selectedTargets.length > 0);
    confirmLabel = "Activate";
    onConfirm = () =>
      submitAndClose(
        buildActivateWithCostObjectsAction(
          request.object.handle,
          request.ability.handle,
          selectedHandles,
          selectedTargets[0] ?? null,
        ),
      );
  } else if (request.kind === "ninjutsu") {
    title = `Ninjutsu — ${cardTitle(request.object)}`;
    subtitle = "Choose an unblocked attacker you control to return to hand.";
    canConfirm = selectedHandles.length === 1;
    confirmLabel = "Activate Ninjutsu";
    onConfirm = () => {
      const attacker = selectedHandles[0];
      if (!attacker) return;
      submitAndClose(
        buildNinjutsuAction(
          request.object.handle,
          request.ability.handle,
          attacker,
        ),
      );
    };
  } else if (request.kind === "emblem") {
    title = request.label;
    subtitle = "Choose a creature you control to sacrifice.";
    canConfirm = selectedHandles.length === 1;
    confirmLabel = "Activate emblem";
    onConfirm = () => {
      const creature = selectedHandles[0];
      if (!creature) return;
      submitAndClose(buildActivateEmblemAction(request.emblemIndex, creature));
    };
  } else if (request.kind === "land-entry-color") {
    title = cardTitle(request.object);
    subtitle = "Choose a color as this land enters the battlefield.";
    canConfirm = true;
    confirmLabel = "Play land";
    onConfirm = () =>
      submitAndClose(
        buildPlayLandWithEntryColorAction(request.object.handle, selectedColor),
      );
  } else if (request.kind === "land-entry-reveal") {
    title = cardTitle(request.object);
    subtitle = "Optionally reveal a card from your hand as this land enters.";
    canConfirm = true;
    confirmLabel =
      selectedHandles.length > 0 ? "Play & reveal" : "Play without revealing";
    onConfirm = () =>
      submitAndClose(
        buildPlayLandWithEntryRevealAction(
          request.object.handle,
          selectedHandles[0] ?? null,
        ),
      );
  }

  const creatureCandidates =
    request.kind === "creatures"
      ? zoneObjects.myCreatures.filter(
          (c) => c.handle !== request.object.handle,
        )
      : zoneObjects.myCreatures;

  const costObjectCandidates =
    request.kind === "cost-objects"
      ? [
          ...zoneObjects.myBattlefield,
          ...zoneObjects.myHand,
          ...zoneObjects.myGraveyard,
        ].filter(
          (obj, idx, arr) =>
            arr.findIndex((o) => o.handle === obj.handle) === idx,
        )
      : [];

  const revealCandidates =
    request.kind === "land-entry-reveal"
      ? zoneObjects.myHand.filter((c) => c.handle !== request.object.handle)
      : [];

  return (
    <div
      className={s.sheetBackdrop}
      role="dialog"
      aria-modal="true"
      aria-label={title}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className={s.sheetPanel}>
        <div className={s.sheetHeader}>
          <h2 className={s.sheetTitle}>{title}</h2>
          {subtitle && <p className={s.sheetSubtitle}>{subtitle}</p>}
        </div>

        {(request.kind === "untargeted-x" ||
          request.kind === "cycle-x" ||
          request.kind === "loyalty-x") && (
          <div className={s.sheetSection}>
            <span className={s.sheetLabel}>Value for X</span>
            <div className={s.stepperRow}>
              <button
                type="button"
                className={s.stepperButton}
                aria-label="Decrease X"
                disabled={pending || chosenX <= 0}
                onClick={() => setChosenX((v) => Math.max(0, v - 1))}
              >
                -
              </button>
              <span className={s.stepperValue}>{chosenX}</span>
              <button
                type="button"
                className={s.stepperButton}
                aria-label="Increase X"
                disabled={pending}
                onClick={() => setChosenX((v) => v + 1)}
              >
                +
              </button>
            </div>
          </div>
        )}

        {(request.kind === "creatures" ||
          request.kind === "ninjutsu" ||
          request.kind === "emblem") && (
          <div className={s.sheetSection}>
            <span className={s.sheetLabel}>
              {request.kind === "ninjutsu"
                ? "Attacker to return"
                : request.kind === "emblem"
                  ? "Creature to sacrifice"
                  : "Creatures to tap"}
            </span>
            {creatureCandidates.length === 0 ? (
              <p className={s.emptyNote}>No eligible creatures on battlefield.</p>
            ) : (
              <div className={s.optionGrid}>
                {creatureCandidates.map((creature) => {
                  const selected = selectedHandles.includes(creature.handle);
                  return (
                    <button
                      key={creature.handle}
                      type="button"
                      className={s.chipButton}
                      data-selected={selected ? "true" : undefined}
                      disabled={pending}
                      onClick={() =>
                        toggleHandle(
                          creature.handle,
                          request.kind === "creatures",
                        )
                      }
                    >
                      {cardTitle(creature)}
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}

        {request.kind === "cost-objects" && (
          <div className={s.sheetSection}>
            <span className={s.sheetLabel}>Cost objects</span>
            {costObjectCandidates.length === 0 ? (
              <p className={s.emptyNote}>No eligible objects found.</p>
            ) : (
              <div className={s.optionGrid}>
                {costObjectCandidates.map((obj) => {
                  const selected = selectedHandles.includes(obj.handle);
                  return (
                    <button
                      key={obj.handle}
                      type="button"
                      className={s.chipButton}
                      data-selected={selected ? "true" : undefined}
                      disabled={pending}
                      onClick={() => toggleHandle(obj.handle, true)}
                    >
                      {cardTitle(obj)}
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}

        {(request.kind === "target" ||
          request.kind === "loyalty-x" ||
          (request.kind === "cost-objects" && request.needsTarget)) && (
          <div className={s.sheetSection}>
            <span className={s.sheetLabel}>
              {request.kind === "target" && request.multi
                ? "Targets"
                : "Target"}
            </span>
            {allTargets.length === 0 ? (
              <p className={s.emptyNote}>No visible targets.</p>
            ) : (
              <div className={s.optionList}>
                {allTargets.map((target) => {
                  const key = playerTargetKey(target);
                  const selected = selectedTargets.some(
                    (entry) => playerTargetKey(entry) === key,
                  );
                  return (
                    <button
                      key={key}
                      type="button"
                      className={s.optionButton}
                      data-selected={selected ? "true" : undefined}
                      disabled={pending}
                      onClick={() =>
                        toggleTarget(
                          target,
                          request.kind === "target" && request.multi,
                        )
                      }
                    >
                      <span>
                        {describeTarget(
                          target,
                          objectByHandle,
                          seatNames,
                          stackLabelByHandle,
                          zoneObjects.graveyardHandles,
                        )}
                      </span>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}

        {request.kind === "land-entry-color" && (
          <div className={s.sheetSection}>
            <span className={s.sheetLabel}>Color</span>
            <div className={s.optionGrid}>
              {ENTRY_COLORS.map((entry) => (
                <button
                  key={entry.color}
                  type="button"
                  className={s.chipButton}
                  data-selected={
                    selectedColor === entry.color ? "true" : undefined
                  }
                  disabled={pending}
                  onClick={() => setSelectedColor(entry.color)}
                >
                  {entry.label}
                </button>
              ))}
            </div>
          </div>
        )}

        {request.kind === "land-entry-reveal" && (
          <div className={s.sheetSection}>
            <span className={s.sheetLabel}>Reveal from hand (optional)</span>
            <div className={s.optionGrid}>
              <button
                type="button"
                className={s.chipButton}
                data-selected={selectedHandles.length === 0 ? "true" : undefined}
                disabled={pending}
                onClick={() => setSelectedHandles([])}
              >
                Don’t reveal
              </button>
              {revealCandidates.map((card) => {
                const selected = selectedHandles.includes(card.handle);
                return (
                  <button
                    key={card.handle}
                    type="button"
                    className={s.chipButton}
                    data-selected={selected ? "true" : undefined}
                    disabled={pending}
                    onClick={() => toggleHandle(card.handle, false)}
                  >
                    {cardTitle(card)}
                  </button>
                );
              })}
            </div>
          </div>
        )}

        <div className={s.sheetFooter}>
          {(request.kind === "land-entry-color" ||
            request.kind === "land-entry-reveal") && (
            <ActionButton
              disabled={pending}
              onClick={() =>
                submitAndClose(buildPlayLandAction(request.object.handle))
              }
            >
              Play normally
            </ActionButton>
          )}
          <ActionButton disabled={pending} onClick={onClose}>
            Cancel
          </ActionButton>
          <ActionButton
            disabled={pending || !canConfirm}
            onClick={onConfirm}
          >
            {confirmLabel}
          </ActionButton>
        </div>
      </div>
    </div>
  );
}
