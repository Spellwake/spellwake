import { useId, useMemo, useState, type ReactElement } from "react";
import { motion } from "motion/react";
import { Plus } from "@spellwake/ui/icons";
import {
  ActionButton,
  Dialog,
  QuantityControl,
  SelectMenu,
  SettingSwitch,
} from "@spellwake/ui";
import { CubeBox } from "@spellwake/deck-box";
import type { CubeRules } from "@spellwake/application-contracts";
import { toArtCropUrl } from "../../data/scryfall-images";
import * as s from "./cube-draft-rules.css";

const CUBE_MODEL_URL = `${import.meta.env.BASE_URL}models/cube_fatpack_box.glb`;
const WILDCARD_TAG = "__any__";

const SPRING_PLATE = {
  type: "spring" as const,
  stiffness: 480,
  damping: 36,
};

type RulesTab = "rules" | "slots";
type CollationSlot = NonNullable<CubeRules["collationSlots"]>[number];

/**
 * Wraps the shared `@spellwake/ui` `QuantityControl` with direct numeric input
 * (`edit`), matching card quantity editing in Deck/Cube Builder without rolling
 * digit animations.
 */
function RuleQuantityControl({
  label,
  value,
  min,
  max,
  onCommit,
  onRemove,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  onCommit: (next: number) => void;
  onRemove?: (() => void) | undefined;
}): ReactElement {
  const [draft, setDraft] = useState<string | null>(null);
  const removeOnDecrease = Boolean(onRemove) && value <= min;
  const commit = (): void => {
    if (draft === null) return;
    const parsed = Number.parseInt(draft.trim(), 10);
    setDraft(null);
    if (!Number.isNaN(parsed)) {
      if (parsed === 0 && onRemove) {
        onRemove();
        return;
      }
      const clamped = Math.max(min, Math.min(max, parsed));
      if (clamped !== value) onCommit(clamped);
    }
  };
  return (
    <QuantityControl
      label={label}
      treatment="joined"
      value={value}
      canDecrease={value > min || removeOnDecrease}
      canIncrease={value < max}
      removeOnDecrease={removeOnDecrease}
      onDecrease={() => {
        setDraft(null);
        if (removeOnDecrease && onRemove) {
          onRemove();
          return;
        }
        onCommit(Math.max(min, value - 1));
      }}
      onIncrease={() => {
        setDraft(null);
        onCommit(Math.min(max, value + 1));
      }}
      edit={{
        draft: draft ?? String(value),
        onChange: (text) => setDraft(text.replace(/[^0-9]/g, "")),
        onCommit: commit,
        onCancel: () => setDraft(null),
      }}
    />
  );
}

export interface CubeDraftRulesDialogProps {
  open: boolean;
  cubeName: string;
  faceArtUrl: string | null;
  mainCardCount: number;
  availableTags: readonly string[];
  rules: CubeRules;
  onChange: (next: CubeRules) => void;
  onClose: () => void;
}

/**
 * Cube Draft Rules modal built on the same stately Split Stage modal shell as
 * Appearance (`CosmeticsDialog`) and Account Settings (`AccountSettingsDialog`):
 * live 3D CubeBox showcase on the left, 34px serif title + spring pill tabs on
 * the right (`Rules` and `Pack slots` for `tagged_slots` collation).
 */
export function CubeDraftRulesDialog({
  open,
  cubeName,
  faceArtUrl,
  mainCardCount,
  availableTags,
  rules,
  onChange,
  onClose,
}: CubeDraftRulesDialogProps): ReactElement {
  const [tab, setTab] = useState<RulesTab>("rules");
  const tabPlateId = useId();
  const formatPlateId = useId();
  const methodPlateId = useId();
  const collationPlateId = useId();

  const poolPerPlayer = rules.packCount * rules.packSize;
  const supportedSeats =
    poolPerPlayer > 0 ? Math.floor(mainCardCount / poolPerPlayer) : 0;
  const maxPicksPerPass = Math.max(
    1,
    Math.min(4, rules.packSize - rules.burnsPerPass),
  );
  const maxBurnsPerPass = Math.max(
    0,
    Math.min(4, rules.packSize - rules.picksPerPass),
  );

  const slots: readonly CollationSlot[] = useMemo(() => {
    if (rules.collationSlots && rules.collationSlots.length > 0) {
      return rules.collationSlots;
    }
    return [{ tag: null, count: rules.packSize }];
  }, [rules.collationSlots, rules.packSize]);

  const slotSum = slots.reduce((acc, slot) => acc + slot.count, 0);
  const slotDelta = rules.packSize - slotSum;

  const tagOptions = useMemo(() => {
    const unique = new Set<string>(availableTags);
    for (const slot of slots) {
      if (slot.tag) unique.add(slot.tag);
    }
    return [
      { value: WILDCARD_TAG, label: "Any card (wildcard)" },
      ...[...unique]
        .sort((a, b) => a.localeCompare(b))
        .map((tag) => ({ value: tag, label: `#${tag}` })),
    ];
  }, [availableTags, slots]);

  const usedSlotKeys = useMemo(
    () => new Set(slots.map((slot) => slot.tag ?? WILDCARD_TAG)),
    [slots],
  );

  const nextUnusedSlotKey = useMemo(() => {
    const sortedTags = [...availableTags].sort((a, b) => a.localeCompare(b));
    for (const tag of sortedTags) {
      if (!usedSlotKeys.has(tag)) return tag;
    }
    if (!usedSlotKeys.has(WILDCARD_TAG)) return WILDCARD_TAG;
    return null;
  }, [availableTags, usedSlotKeys]);

  const updateSlots = (nextSlots: CollationSlot[]): void => {
    onChange({
      ...rules,
      collationMode: "tagged_slots",
      collationSlots: nextSlots,
    });
  };

  const setPackSize = (nextSize: number): void => {
    const packSize = Math.max(5, Math.min(30, nextSize));
    const picksPerPass = Math.min(rules.picksPerPass, packSize);
    const burnsPerPass = Math.min(rules.burnsPerPass, packSize - picksPerPass);
    let nextSlots = rules.collationSlots;
    if (rules.collationMode === "tagged_slots" && nextSlots && nextSlots.length > 0) {
      const currentSum = nextSlots.reduce((acc, sl) => acc + sl.count, 0);
      const diff = packSize - currentSum;
      const last = nextSlots[nextSlots.length - 1]!;
      const adjusted = Math.max(1, Math.min(30, last.count + diff));
      nextSlots = [...nextSlots.slice(0, -1), { ...last, count: adjusted }];
    }
    onChange({
      ...rules,
      packSize,
      picksPerPass,
      burnsPerPass,
      collationSlots: nextSlots,
    });
  };

  const showcaseFaceArt = faceArtUrl ? (toArtCropUrl(faceArtUrl) ?? faceArtUrl) : null;

  return (
    <Dialog
      open={open}
      title="Draft rules"
      chrome="bare"
      className={s.modalShell}
      onClose={onClose}
    >
      <div className={s.modalBody}>
        <div className={s.showcaseChamber}>
          <span className={s.showcaseGlow} aria-hidden="true" />
          <div className={s.cubeStage}>
            <CubeBox
              name={cubeName || "Untitled Cube"}
              faceArt={showcaseFaceArt}
              modelUrl={CUBE_MODEL_URL}
              className={s.cubeBoxCanvas}
              stageClassName={s.cubeBoxCanvas}
              onInspect={() => {}}
            />
          </div>
          <div className={s.showcaseCaption}>
            <h3 className={s.showcaseTitle}>
              {rules.isCommanderCube ? "Commander Draft" : "Standard Draft"}
            </h3>
            <p className={s.showcaseSubtitle}>
              {rules.draftMethod === "booster_draft" ? "Booster Draft" : "Sealed"}
              {" · "}
              {rules.packCount} × {rules.packSize} cards
              {" · "}
              {rules.minDeckSize}-card deck
            </p>
            <span className={s.showcasePill}>
              {supportedSeats >= 2
                ? `Up to ${Math.min(8, supportedSeats)} seats (${poolPerPlayer} / player)`
                : `Needs ${poolPerPlayer * 2} cards for 2 seats`}
            </span>
          </div>
        </div>

        <div className={s.controlsPane}>
          <div className={s.headerRow}>
            <h2 className={s.title}>Draft rules</h2>
          </div>

          <div
            className={s.tabStrip}
            role="tablist"
            aria-label="Draft rule sections"
          >
            {(
              [
                ["rules", "Rules"],
                ["slots", "Pack slots"],
              ] as const
            ).map(([id, label]) => {
              const isActive = tab === id;
              const hasSlotIssue =
                id === "slots" &&
                rules.collationMode === "tagged_slots" &&
                slotDelta !== 0;
              return (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-selected={isActive}
                  tabIndex={isActive ? 0 : -1}
                  className={s.sectionTab}
                  onClick={() => setTab(id)}
                >
                  <span>{label}</span>
                  {hasSlotIssue && (
                    <span
                      className={s.tabIssueDot}
                      aria-label="Pack slot issue"
                    />
                  )}
                  {isActive && (
                    <motion.span
                      layoutId={`cube-rules-tab-${tabPlateId}`}
                      className={s.sectionIndicator}
                      transition={SPRING_PLATE}
                      aria-hidden="true"
                    />
                  )}
                </button>
              );
            })}
          </div>

          <div className={s.scrollBody} role="tabpanel">
            {tab === "rules" ? (
              <>
                <div className={s.settingRow}>
                  <div className={s.rowMeta}>
                    <span className={s.rowLabel}>Cube format</span>
                    <span className={s.rowHint}>
                      Sets default pack size, picks, deck minimum, and life
                    </span>
                  </div>
                  <div className={s.pillGroup} role="group" aria-label="Cube format">
                    {(
                      [
                        [false, "Standard"],
                        [true, "Commander"],
                      ] as const
                    ).map(([isCmd, label]) => {
                      const active = rules.isCommanderCube === isCmd;
                      return (
                        <button
                          key={label}
                          type="button"
                          aria-pressed={active}
                          className={s.inlinePillTab}
                          onClick={() => {
                            const nextPackSize = isCmd ? 20 : 15;
                            const nextPicks = isCmd ? 2 : 1;
                            onChange({
                              ...rules,
                              isCommanderCube: isCmd,
                              packSize: nextPackSize,
                              picksPerPass: nextPicks,
                              burnsPerPass: Math.min(
                                rules.burnsPerPass,
                                nextPackSize - nextPicks,
                              ),
                              minDeckSize: isCmd ? 60 : 40,
                              startingLife: isCmd ? 40 : 20,
                            });
                          }}
                        >
                          {active && (
                            <motion.span
                              layoutId={`cube-format-${formatPlateId}`}
                              className={s.pillPlate}
                              transition={SPRING_PLATE}
                            />
                          )}
                          <span className={s.pillLabel}>{label}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className={s.settingRow}>
                  <div className={s.rowMeta}>
                    <span className={s.rowLabel}>Draft method</span>
                  </div>
                  <div className={s.pillGroup} role="group" aria-label="Draft method">
                    {(
                      [
                        ["booster_draft", "Booster Draft"],
                        ["sealed", "Sealed"],
                      ] as const
                    ).map(([method, label]) => {
                      const active = rules.draftMethod === method;
                      return (
                        <button
                          key={method}
                          type="button"
                          aria-pressed={active}
                          className={s.inlinePillTab}
                          onClick={() => onChange({ ...rules, draftMethod: method })}
                        >
                          {active && (
                            <motion.span
                              layoutId={`cube-method-${methodPlateId}`}
                              className={s.pillPlate}
                              transition={SPRING_PLATE}
                            />
                          )}
                          <span className={s.pillLabel}>{label}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className={s.settingRow}>
                  <span className={s.rowLabel}>Packs per player</span>
                  <RuleQuantityControl
                    label="Packs per player"
                    value={rules.packCount}
                    min={1}
                    max={12}
                    onCommit={(packCount) => onChange({ ...rules, packCount })}
                  />
                </div>

                <div className={s.settingRow}>
                  <span className={s.rowLabel}>Cards per pack</span>
                  <RuleQuantityControl
                    label="Cards per pack"
                    value={rules.packSize}
                    min={5}
                    max={30}
                    onCommit={setPackSize}
                  />
                </div>

                {rules.draftMethod === "booster_draft" && (
                  <>
                    <div className={s.settingRow}>
                      <span className={s.rowLabel}>Picks per pass</span>
                      <RuleQuantityControl
                        label="Picks per pass"
                        value={rules.picksPerPass}
                        min={1}
                        max={maxPicksPerPass}
                        onCommit={(picksPerPass) =>
                          onChange({ ...rules, picksPerPass })
                        }
                      />
                    </div>

                    <div className={s.settingRow}>
                      <span className={s.rowLabel}>Burns per pass</span>
                      <RuleQuantityControl
                        label="Burns per pass"
                        value={rules.burnsPerPass}
                        min={0}
                        max={maxBurnsPerPass}
                        onCommit={(burnsPerPass) =>
                          onChange({ ...rules, burnsPerPass })
                        }
                      />
                    </div>
                  </>
                )}

                <div className={s.settingRow}>
                  <span className={s.rowLabel}>Minimum deck size</span>
                  <RuleQuantityControl
                    label="Minimum deck size"
                    value={rules.minDeckSize}
                    min={30}
                    max={100}
                    onCommit={(minDeckSize) =>
                      onChange({ ...rules, minDeckSize })
                    }
                  />
                </div>

                <div className={s.settingRow}>
                  <span className={s.rowLabel}>Starting life</span>
                  <RuleQuantityControl
                    label="Starting life"
                    value={rules.startingLife}
                    min={10}
                    max={60}
                    onCommit={(startingLife) =>
                      onChange({ ...rules, startingLife })
                    }
                  />
                </div>

                <div className={s.settingRow}>
                  <div className={s.rowMeta}>
                    <span className={s.rowLabel}>Unlimited basic lands</span>
                    <span className={s.rowHint}>
                      Allow free basic lands during deckbuilding
                    </span>
                  </div>
                  <SettingSwitch
                    label="Unlimited basic lands"
                    checked={rules.unlimitedBasicLands}
                    onCheckedChange={(unlimitedBasicLands) =>
                      onChange({ ...rules, unlimitedBasicLands })
                    }
                  />
                </div>
              </>
            ) : (
              <>
                <div className={s.settingRow}>
                  <div className={s.rowMeta}>
                    <span className={s.rowLabel}>Pack collation</span>
                    <span className={s.rowHint}>
                      Seed specific card tags into every booster pack
                    </span>
                  </div>
                  <div className={s.pillGroup} role="group" aria-label="Pack collation">
                    {(
                      [
                        ["random", "Random"],
                        ["tagged_slots", "Tagged slots"],
                      ] as const
                    ).map(([mode, label]) => {
                      const active = rules.collationMode === mode;
                      return (
                        <button
                          key={mode}
                          type="button"
                          aria-pressed={active}
                          className={s.inlinePillTab}
                          onClick={() => {
                            if (mode === "random") {
                              onChange({
                                ...rules,
                                collationMode: "random",
                                collationSlots: null,
                              });
                            } else {
                              const firstTag = availableTags[0] ?? null;
                              const seeded: CollationSlot[] =
                                rules.collationSlots &&
                                rules.collationSlots.length > 0
                                  ? [...rules.collationSlots]
                                  : firstTag
                                    ? [
                                        { tag: firstTag, count: 1 },
                                        {
                                          tag: null,
                                          count: Math.max(1, rules.packSize - 1),
                                        },
                                      ]
                                    : [{ tag: null, count: rules.packSize }];
                              onChange({
                                ...rules,
                                collationMode: "tagged_slots",
                                collationSlots: seeded,
                              });
                            }
                          }}
                        >
                          {active && (
                            <motion.span
                              layoutId={`cube-collation-${collationPlateId}`}
                              className={s.pillPlate}
                              transition={SPRING_PLATE}
                            />
                          )}
                          <span className={s.pillLabel}>{label}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                {rules.collationMode === "tagged_slots" && (
                  <div className={s.slotsSection}>
                    <div
                      className={s.slotsStatusBar}
                      data-mismatch={slotDelta !== 0 ? "true" : undefined}
                    >
                      <span>
                        {slotSum} / {rules.packSize} cards per pack assigned
                      </span>
                      <span>
                        {slotDelta === 0
                          ? "Matches pack size"
                          : slotDelta > 0
                            ? `${slotDelta} remaining`
                            : `${Math.abs(slotDelta)} over pack size`}
                      </span>
                    </div>

                    <div className={s.slotList}>
                      {slots.map((slot, index) => {
                        const currentKey = slot.tag ?? WILDCARD_TAG;
                        const rowOptions = tagOptions.filter(
                          (opt) =>
                            opt.value === currentKey ||
                            !usedSlotKeys.has(opt.value),
                        );
                        return (
                          <div key={index} className={s.slotRow}>
                            <SelectMenu
                              size="compact"
                              label={`Slot ${index + 1} tag`}
                              value={currentKey}
                              options={rowOptions}
                              onValueChange={(value) => {
                                const nextTag =
                                  value === WILDCARD_TAG ? null : value;
                                updateSlots(
                                  slots.map((item, i) =>
                                    i === index
                                      ? { ...item, tag: nextTag }
                                      : item,
                                  ),
                                );
                              }}
                            />
                            <RuleQuantityControl
                              label={`Slot ${index + 1} count`}
                              value={slot.count}
                              min={1}
                              max={rules.packSize}
                              onCommit={(count) =>
                                updateSlots(
                                  slots.map((item, i) =>
                                    i === index ? { ...item, count } : item,
                                  ),
                                )
                              }
                              onRemove={
                                slots.length > 1
                                  ? () =>
                                      updateSlots(
                                        slots.filter((_, i) => i !== index),
                                      )
                                  : undefined
                              }
                            />
                          </div>
                        );
                      })}
                    </div>

                    <div className={s.slotActions}>
                      <ActionButton
                        treatment="compact-form"
                        icon={<Plus />}
                        disabled={nextUnusedSlotKey === null}
                        onClick={() => {
                          if (nextUnusedSlotKey === null) return;
                          updateSlots([
                            ...slots,
                            {
                              tag:
                                nextUnusedSlotKey === WILDCARD_TAG
                                  ? null
                                  : nextUnusedSlotKey,
                              count: Math.max(1, slotDelta > 0 ? slotDelta : 1),
                            },
                          ]);
                        }}
                      >
                        Add slot
                      </ActionButton>
                    </div>
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      </div>
    </Dialog>
  );
}
