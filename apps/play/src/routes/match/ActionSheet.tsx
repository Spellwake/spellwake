import { useEffect, useMemo, useState, type ReactElement } from "react";
import {
  playerTargetKey,
  type PlayerObject,
  type PlayerSnapshot,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import { abilityRulesText } from "../../match/ability-rules";
import { ColorChoices, Stepper } from "./DecisionCard";
import { DecisionWorkspace, RulesText } from "./DecisionStage";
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

const ENTRY_COLORS: readonly EntryManaColor[] = [
  "white",
  "blue",
  "black",
  "red",
  "green",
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
  faceOf,
  snapshot,
  seatNames,
  pending,
  onSubmit,
  onClose,
}: {
  request: ActionSheetRequest | null;
  faceOf?: (object: PlayerObject) => string | undefined;
  snapshot: PlayerSnapshot;
  seatNames: ReadonlyMap<string, string>;
  pending: boolean;
  onSubmit: (action: MatchActionCommand) => void;
  onClose: () => void;
}): ReactElement | null {
  const [xIndex, setXIndex] = useState(0);
  const [selectedTargets, setSelectedTargets] = useState<PlayerTarget[]>([]);
  const [selectedHandles, setSelectedHandles] = useState<string[]>([]);
  const [selectedColor, setSelectedColor] = useState<EntryManaColor | null>(
    null,
  );
  const [normal, setNormal] = useState(false);

  useEffect(() => {
    setXIndex(0);
    setSelectedTargets([]);
    setSelectedHandles([]);
    setSelectedColor(null);
    setNormal(false);
  }, [request]);

  const objectByHandle = useMemo(
    () => new Map(snapshot.visibleObjects.map((o) => [o.handle, o] as const)),
    [snapshot.visibleObjects],
  );
  const stackLabelByHandle = useMemo(
    () => new Map(snapshot.stack.map((e) => [e.handle, e.label] as const)),
    [snapshot.stack],
  );

  const zoneObjects = useMemo(() => {
    const byType = (
      type: string,
      ownerSeatId: string | null,
    ): PlayerObject[] => {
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

  const choices = "ability" in request ? request.ability.activation?.xChoices : undefined;
  const chosen = choices?.[xIndex];
  const chosenX = chosen?.x ?? xIndex;
  const validX = !choices || chosen !== undefined;
  let title = "Choose action";
  let subtitle = "ability" in request ? abilityRulesText(request.ability) : "";
  let canConfirm = false;
  let onConfirm: () => void = () => {};

  if (request.kind === "target") {
    title = cardTitle(request.object);
    const optionalTargets = request.multi && /\bup to\b/i.test(subtitle);
    canConfirm = optionalTargets || selectedTargets.length > 0;
    onConfirm = () => {
      if (!optionalTargets && selectedTargets.length === 0) return;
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
    canConfirm = validX;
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
    canConfirm = validX;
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
    canConfirm = validX && selectedTargets.length > 0 &&
      (!chosen?.targets || chosen.targets.some(t =>
        playerTargetKey(t) === playerTargetKey(selectedTargets[0]!)));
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
    canConfirm = selectedHandles.length > 0;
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
    canConfirm =
      selectedHandles.length > 0 &&
      (!request.needsTarget || selectedTargets.length > 0);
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
    canConfirm = selectedHandles.length === 1;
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
    onConfirm = () => {
      const creature = selectedHandles[0];
      if (!creature) return;
      submitAndClose(buildActivateEmblemAction(request.emblemIndex, creature));
    };
  } else if (request.kind === "land-entry-color") {
    title = "Choose a color";
    canConfirm = normal || !!selectedColor;
    onConfirm = () => {
      if (normal) submitAndClose(buildPlayLandAction(request.object.handle));
      else if (selectedColor)
        submitAndClose(
          buildPlayLandWithEntryColorAction(
            request.object.handle,
            selectedColor,
          ),
        );
    };
  } else if (request.kind === "land-entry-reveal") {
    title = cardTitle(request.object);
    subtitle = "Optionally reveal a card from your hand as this land enters.";
    canConfirm = true;
    onConfirm = () =>
      normal
        ? submitAndClose(buildPlayLandAction(request.object.handle))
        : submitAndClose(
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

  const costObjectCandidates = (() => {
    if (request.kind !== "cost-objects") return [];
    const costPrefix = subtitle.split(":")[0]?.toLowerCase() ?? "";
    const dedupe = (items: PlayerObject[]) =>
      items.filter(
        (obj, idx, arr) =>
          arr.findIndex((o) => o.handle === obj.handle) === idx,
      );
    if (/\bdiscard\b/.test(costPrefix)) {
      const hand = zoneObjects.myHand.filter(
        (o) => o.handle !== request.object.handle,
      );
      if (hand.length > 0) return dedupe(hand);
    }
    if (/\bexile\b/.test(costPrefix) && /\bgraveyard\b/.test(costPrefix)) {
      const gy = zoneObjects.myGraveyard.filter(
        (o) => o.handle !== request.object.handle,
      );
      if (gy.length > 0) return dedupe(gy);
    }
    if (/\bsacrifice\b/.test(costPrefix)) {
      const excludeSelf = /\banother\b/.test(costPrefix);
      const pool = /\bcreature\b/.test(costPrefix)
        ? zoneObjects.myCreatures
        : zoneObjects.myBattlefield;
      const filtered = excludeSelf
        ? pool.filter((o) => o.handle !== request.object.handle)
        : pool;
      if (filtered.length > 0) return dedupe(filtered);
    }
    if (/\btap\b/.test(costPrefix)) {
      const untapped = zoneObjects.myBattlefield.filter(
        (o) => !o.tapped && o.handle !== request.object.handle,
      );
      if (untapped.length > 0) return dedupe(untapped);
    }
    return dedupe([
      ...zoneObjects.myBattlefield,
      ...zoneObjects.myHand,
      ...zoneObjects.myGraveyard,
    ]);
  })();

  const targetCandidates = chosen?.targets ?? (
    "ability" in request &&
    request.ability.activation?.targets &&
    request.ability.activation.targets.length > 0
      ? request.ability.activation.targets
      : allTargets);

  const revealCandidates =
    request.kind === "land-entry-reveal"
      ? zoneObjects.myHand.filter((c) => c.handle !== request.object.handle)
      : [];

  const face =
    "object" in request && request.object.identity.kind === "known"
      ? { name: cardTitle(request.object), src: faceOf?.(request.object) }
      : null;
  const variable =
    request.kind === "untargeted-x" ||
    request.kind === "cycle-x" ||
    request.kind === "loyalty-x";
  return (
    <DecisionWorkspace
      title={variable ? "Choose X" : title}
      face={face}
      pending={pending}
      onCancel={onClose}
      enabled={canConfirm}
      onConfirm={onConfirm}
    >
      {subtitle && (
          <p className={s.sheetSubtitle}>
            <RulesText text={subtitle} />
          </p>
        )}
      {variable && (
        <Stepper
          label="Value of X"
          value={chosenX}
          least={choices?.[0]?.x ?? 0}
          most={choices?.at(-1)?.x ?? Number.MAX_SAFE_INTEGER}
          canAdd={!choices || xIndex + 1 < choices.length}
          disabled={pending}
          onStep={(delta) => {
            setXIndex((value) => value + delta);
            setSelectedTargets([]);
          }}
        />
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
            {request.kind === "target" && request.multi ? "Targets" : "Target"}
          </span>
          {targetCandidates.length === 0 ? (
            <p className={s.emptyNote}>No visible targets.</p>
          ) : (
            <div className={s.optionList}>
              {targetCandidates.map((target) => {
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
        <ColorChoices
          options={ENTRY_COLORS.map((color) => ({ id: color, label: color }))}
          value={normal ? null : selectedColor}
          onChange={(id) => {
            const option = ENTRY_COLORS.find((color) => color === id);
            if (option) {
              setNormal(false);
              setSelectedColor(option);
            }
          }}
          disabled={pending}
        />
      )}
      {request.kind === "land-entry-reveal" && (
        <div className={s.sheetSection}>
          <span className={s.sheetLabel}>Reveal from hand (optional)</span>
          <div className={s.optionGrid}>
            <button
              type="button"
              className={s.chipButton}
              data-selected={
                !normal && selectedHandles.length === 0 ? "true" : undefined
              }
              disabled={pending}
              onClick={() => {
                setNormal(false);
                setSelectedHandles([]);
              }}
            >
              Don’t reveal
            </button>
            {revealCandidates.map((card) => {
              const selected = !normal && selectedHandles.includes(card.handle);
              return (
                <button
                  key={card.handle}
                  type="button"
                  className={s.chipButton}
                  data-selected={selected ? "true" : undefined}
                  disabled={pending}
                  onClick={() => {
                    setNormal(false);
                    setSelectedHandles([card.handle]);
                  }}
                >
                  {cardTitle(card)}
                </button>
              );
            })}
          </div>
        </div>
      )}

      {(request.kind === "land-entry-color" ||
        request.kind === "land-entry-reveal") && (
        <button
          className={s.optionButton}
          type="button"
          aria-pressed={normal}
          data-selected={normal}
          disabled={pending}
          onClick={() => setNormal(!normal)}
        >
          Play normally
        </button>
      )}
    </DecisionWorkspace>
  );
}
