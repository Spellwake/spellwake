import { divisionAmount } from "@spellwake/application-contracts";
import { setDivisionShare } from "../../match/target-list";
import { useState, type ComponentProps, type ReactElement } from "react";
import {
  playerTargetKey,
  type PlayerDecision,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import { reachableTarget } from "./use-table-choice";
import { availableBattlefieldManaSources } from "../../match/action-wiring";
import { printedModeLabels } from "../../match/cast-mode-labels";
import {
  castFacePrice,
  castFaceReady,
  castFaceReply,
  initialCastDraft,
  parseRulesCount,
  promptObjectsReply,
  removedMode,
  toggledMode,
  type ResolutionCastDraft,
  type CastFaceDomain,
} from "../../match/decision-drafts";
import { decisionMana, decisionManaCost as mana } from "../../match/decision-mana";
import type { ReadyMatch } from "../../match/match-sources";
import {
  immediateSpell, resolutionManaOptions, resolutionRoutes, resolutionStages, resolutionTargets,
  resolutionXLimit, toggleResolutionMana,
} from "../../match/resolution-cast";
import { targetListView, toggleTargetRow } from "../../match/target-list";
import type { Casting, CastFace } from "./casting";
import { anchorOf, castMarks, CastAllocation, CastAmount, CastOptions, CastTotal } from "./CastSteps";
import { range } from "./DecisionCard";
import { DecisionChoiceRows, DecisionStage } from "./DecisionStage";
import * as hud from "./match-hud.css";
import * as table from "./match-table.css";
import { TargetList } from "./TargetList";

const titles: Record<CastFaceDomain["kind"], string> = {
  "impulse-cast": "Cast from exile",
  "madness-cast": "Cast for madness",
  "suspended-cast": "Cast suspended spell",
  "rebound-cast": "Cast via rebound",
  "cascade-cast": "Cast via cascade",
};
type Progress = {
  decision: string;
  route: string;
  step: number;
  draft: ResolutionCastDraft;
  taps: readonly string[];
  manaSource?: { handle: string; output?: string } | null;
  previous?: Progress | null;
};

function priceLabel(face: CastFaceDomain, draft: ResolutionCastDraft) {
  const price = castFacePrice(face, draft);
  const generic = price?.generic ?? 0;
  const parts = [
    generic ? "{" + generic + "}" : "",
    ...(price?.required.map(([color, amount]) => mana(color, amount)) ?? []),
  ];
  if (face.kind === "impulse-cast" && !draft.useAlternative) {
    const life =
      draft.hybridChoices.filter(
        (pick, i) =>
          pick === "third" ||
          (pick === "second" && face.hybridSymbols?.[i]?.secondIsLife),
      ).length * 2;
    if (life) parts.push(" " + life + " life");
  }
  return parts.join("").trim() || "{0}";
}

/** A resolving spell uses the same casting surfaces but must send one atomic
 * decision reply, including any mana abilities, instead of a priority action. */
export function useResolutionCast(
  decision: PlayerDecision | undefined,
  source: ReadyMatch,
  faceOf: (id: string) => CastFace | null,
  describe: (target: PlayerTarget) => string,
  pending: boolean,
): Partial<Casting> | null {
  const [progress, setProgress] = useState<Progress | null>(null);
  if (!decision) return null;
  const spell = immediateSpell(decision, source.snapshot.visibleObjects);
  if (spell && source.snapshot.turn) {
    const { handle } = spell;
    const sourceFace = { source: handle, highlights: [], links: [], face: faceOf(handle) ?? spell.face };
    // Subsequent prompts keep their normal target or mode reply handlers.
    if (!spell.offer) return { activeSource: handle, sourceFace };
    const choose = (objects: string[]) => {
      if (!pending) void source.sendAction({
        kind: "choose", decision: decision.decision, response: promptObjectsReply(objects),
      });
    };
    return {
      activeSource: handle,
      sourceFace,
      ui: {
        marks: new Map(), seatMarks: new Map(), lines: [], status: null,
        onCard: () => false, onSeat: () => false,
        primary: { label: "Cast", pending, disabled: pending, onActivate: () => choose([handle]) },
        skip: { label: "Skip cast", pending, onActivate: () => choose([]) },
        secondary: null,
      },
    };
  }
  const options = resolutionRoutes(decision.domain, faceOf);
  if (!options.length) return null;
  const id = decision.decision;
  const current = progress?.decision === id ? progress : null;
  const route = options.find((option) => option.id === current?.route);
  const { snapshot, seatNames } = source;
  const viewer = snapshot.players.find(
    (player) => player.seatId === snapshot.viewerSeatId,
  );
  const pool =
    viewer?.manaPool.map(({ color, amount }) => ({
      color,
      amount: Number(amount),
    })) ?? [];
  const restricted =
    viewer?.restrictedMana?.map(({ color, amount }) => ({
      color,
      amount: Number(amount),
    })) ?? [];
  const panel = (element: ReactElement): Partial<Casting> => ({
    panel: element,
  });
  const send = (response: ReturnType<typeof castFaceReply>) => {
    if (!pending)
      void source.sendAction({ kind: "choose", decision: id, response });
  };
  if (!current || !route || current.step < 0) {
    const first = options[0]!.face;
    const start = (key: string) => {
      if (pending) return;
      const choice = options.find(option => option.id === key);
      if (!choice) return;
      const draft = current?.route === key ? current.draft : initialCastDraft(choice.face);
      if (!resolutionStages(choice.face, draft).length && castFaceReady(choice.face, draft))
        send(castFaceReply(choice.face, draft, pool, choice.variant, [], restricted));
      else setProgress({ decision: id, route: key, step: 0, draft, taps: [] });
    };
    // Every optional cast starts on the table, including a lone eligible half.
    // Neither changing a face nor backing out may answer the rules decision.
    if (snapshot.turn) {
      const choice = options.length === 1 ? options[0] : route;
      const pick = (key: string) => {
        const option = options.find(item => item.id === key);
        if (!pending && option) setProgress({
          decision: id, route: key, step: -1, draft: initialCastDraft(option.face), taps: [],
        });
      };
      const { marks, seatMarks } = castMarks(first.spell, [], [], []);
      return {
        activeSource: first.spell,
        sourceFace: { source: first.spell, face: faceOf(first.spell) ?? { name: "Spell" }, highlights: [], links: [] },
        controls: options.length > 1 ? (
          <CastOptions
            label="Cast face"
            value={choice?.id ?? ""}
            disabled={pending}
            options={options.map(option => ({
              value: option.id,
              label: option.id === "left" ? "Left half" : option.id === "right" ? "Right half"
                : option.id === "normal" ? "Main spell" : "Adventure",
            }))}
            onValueChange={pick}
          />
        ) : null,
        ui: {
          marks, seatMarks, lines: [], status: null, onCard: () => false, onSeat: () => false,
          primary: {
            label: options.length > 1 ? "Cast" : choice?.id === "adventure" ? "Cast Adventure"
              : choice?.id === "right" ? "Cast right half" : titles[first.kind],
            pending, disabled: !choice, onActivate: () => { if (choice) start(choice.id); },
          },
          skip: { label: "Skip cast", pending, onActivate: () => send({ kind: "decline" }) },
          secondary: null,
        },
      };
    }
    return panel(
      <DecisionStage
        key={id}
        pending={pending}
        title={
          options[0]!.id === "cast" ? titles[first.kind] : "Choose how to cast"
        }
        face={faceOf(first.spell)}
        choices={[...options, { id: "skip", label: "Skip cast" }]}
        selected={current ? [current.route] : []}
        onChoose={key => key === "skip" ? send({ kind: "decline" }) : start(key)}
      />,
    );
  }
  const { face, variant } = route;
  const { step, draft } = current;
  const card = faceOf(face.spell);
  const sequence = resolutionStages(face, draft);
  const stage = sequence[step];
  const key = id + ":" + step;
  const back = () => {
    if (!pending) setProgress({ ...current, step: step - 1, taps: [], previous: null, manaSource: null });
  };
  const undo = () => {
    if (pending) return;
    if (current.previous) setProgress(current.previous);
    else back();
  };
  const edit = (next: ResolutionCastDraft) => {
    if (!pending) setProgress({ ...current, draft: next, previous: current });
  };
  const advance = (next: ResolutionCastDraft) => {
    if (pending) return;
    if (step + 1 < resolutionStages(face, next).length)
      setProgress({ ...current, draft: next, step: step + 1, previous: null });
    else if (castFaceReady(face, next))
      send(castFaceReply(face, next, pool, variant, [], restricted));
  };
  const shared = { pending, face: card, onBack: back };
  const rail = ({
    title, enabled, confirm, maximum, pickedCount, close, locked = [], ...rows
  }: ComponentProps<typeof DecisionChoiceRows> & {
    title: string;
    enabled: boolean;
    confirm: () => void;
    maximum?: number;
    pickedCount?: number;
    close?: () => void;
    locked?: PlayerTarget[];
  }): Partial<Casting> => {
    const { marks, seatMarks } = castMarks(face.spell, locked, [], []);
    return {
      activeSource: face.spell,
      cancel: close ?? back,
      lockedTargets: locked,
      sourceFace: {
        source: face.spell, face: card ?? { name: "Spell" }, highlights: [], links: [],
        choices: (
          <div key={key} role="group" aria-label={title} className={table.railOptions}>
            <DecisionChoiceRows {...rows} pending={pending} />
          </div>
        ),
      },
      controls: (
        <div className={hud.castControl}>
          <span>{title}</span>
          {maximum !== undefined && <span>{pickedCount ?? rows.picked.length} / {maximum}</span>}
        </div>
      ),
      ui: {
        marks, seatMarks, lines: [], status: null, onCard: () => false, onSeat: () => false,
        primary: { label: "Confirm", pending, disabled: pending || !enabled,
          onActivate: () => { if (enabled && !pending) confirm(); } },
        secondary: { label: !close && current.previous ? "Undo" : "Back",
          disabled: pending, onActivate: close ?? undo },
      },
    };
  };
  if (stage === "cost") {
    const title = "Choose how to cast";
    const choices = [false, true].map(useAlternative => ({
      id: String(useAlternative),
      label: useAlternative ? "Alternative cost" : "Standard cost",
      cost: priceLabel(face, { ...draft, useAlternative }),
    }));
    const selected = [String(draft.useAlternative)];
    if (snapshot.turn) return rail({
      title, choices, picked: selected,
      onChoose: choice => {
        if (choice !== selected[0]) edit({ ...draft, useAlternative: choice === "true" });
      },
      enabled: true, confirm: () => advance(draft),
    });
    return panel(
      <DecisionStage
        {...shared}
        key={key}
        title={title}
        choices={choices}
        selected={selected}
        onChoose={(choice) =>
          advance({ ...draft, useAlternative: choice === "true" })
        }
      />,
    );
  }
  if (stage === "x") {
    const value = Number(draft.chosenX);
    const max = resolutionXLimit(face, draft, pool,
      resolutionManaOptions(availableBattlefieldManaSources(snapshot)));
    const enabled = value <= max && parseRulesCount(draft.chosenX) !== null;
    const onActivate = () => { if (enabled) advance(draft); };
    const controls = <CastAmount label="X" value={value} cost={priceLabel(face, draft)}
      less={!pending && value > 0} more={!pending && value < max}
      onStep={by => {
        if (by < 0 ? value > 0 : value < max)
          edit({ ...draft, chosenX: String(value + by) });
      }} />;
    if (!snapshot.turn)
      return panel(
        <DecisionStage
          {...shared}
          key={key}
          title="Choose X"
          details={controls}
          choices={[]}
          onChoose={() => {}}
          next={{ enabled, onActivate }}
        />,
      );
    const { marks, seatMarks } = castMarks(face.spell, [], [], []);
    return {
      activeSource: face.spell,
      cancel: back,
      sourceFace: { source: face.spell, face: card ?? { name: "Spell" }, highlights: [], links: [] },
      controls,
      ui: {
        marks, seatMarks, lines: [], status: null, onCard: () => false, onSeat: () => false,
        primary: { label: "Continue", pending, disabled: !enabled, onActivate },
        secondary: { label: current.previous ? "Undo" : "Back", disabled: pending, onActivate: undo },
      },
    };
  }
  if (
    typeof stage === "object" &&
    "symbol" in stage &&
    face.kind === "impulse-cast"
  ) {
    const index = stage.symbol;
    const symbol = face.hybridSymbols![index]!;
    const choices = [
      { id: "first", label: mana(symbol.first) },
      {
        id: "second",
        label: symbol.alternateColor
          ? mana(symbol.alternateColor)
          : symbol.secondIsLife
            ? "2 life"
            : "{2}",
      },
      ...(symbol.phyrexian ? [{ id: "third", label: "2 life" }] : []),
    ];
    const select = (side: string) => {
      if (side !== "first" && side !== "second" && side !== "third") return draft;
      const hybridChoices = [...draft.hybridChoices];
      hybridChoices[index] = side;
      return { ...draft, hybridChoices };
    };
    const title = draft.hybridChoices.length > 1
      ? `Hybrid mana · ${index + 1} of ${draft.hybridChoices.length}`
      : "Hybrid mana";
    if (snapshot.turn) {
      const { marks, seatMarks } = castMarks(face.spell, [], [], []);
      return {
        activeSource: face.spell,
        cancel: back,
        sourceFace: { source: face.spell, face: card ?? { name: "Spell" }, highlights: [], links: [] },
        controls: <CastOptions
          label={title}
          value={draft.hybridChoices[index]!}
          disabled={pending}
          options={choices.map(({ id, label }) => ({
            value: id,
            label: label === "{2}" ? "2 generic" : label === "2 life" ? label
              : decisionMana(label.slice(1, -1))?.label.replace(/ mana$/i, "") ?? label,
          }))}
          onValueChange={side => edit(select(side))}
        />,
        ui: {
          marks, seatMarks, lines: [], status: draft.hybridChoices.length > 1 ? title : null,
          onCard: () => false, onSeat: () => false,
          primary: { label: step + 1 < sequence.length ? "Continue" : "Cast", pending, onActivate: () => advance(draft) },
          secondary: { label: current.previous ? "Undo" : "Back", disabled: pending, onActivate: undo },
        },
      };
    }
    return panel(
      <DecisionStage
        {...shared}
        key={key}
        title={title}
        selected={[draft.hybridChoices[index]!]}
        choices={choices}
        onChoose={side => advance(select(side))}
      />,
    );
  }
  if (stage === "modes" && face.kind === "impulse-cast" && face.modes) {
    const modes = face.modes;
    const names = printedModeLabels(card?.rulesText, modes.modes);
    const hasEntwine = modes.entwineIndex !== undefined;
    const entwined = Boolean(hasEntwine && draft.entwine);
    const minModes = entwined ? modes.modes.length : modes.minimum;
    const maxModes = entwined ? modes.modes.length : modes.maximum;
    const selected = [
      ...draft.modes.map((entry) => String(entry.mode)),
      ...(entwined ? ["entwine"] : []),
    ];
    const full = draft.modes.length >= maxModes;
    const repeat = modes.allowRepeat && modes.maximum > 1 && !entwined;
    const multi = maxModes > 1 || minModes === 0 || hasEntwine;
    const title = entwined
      ? "Entwine (all modes)"
      : "Choose " + range(modes.minimum, modes.maximum);
    const choices = [
      ...modes.modes.map(mode => ({
        id: String(mode.index),
        label: names.get(mode.index) ?? "Mode " + (mode.index + 1),
        disabled:
          !entwined &&
          multi &&
          full &&
          (repeat || !draft.modes.some((entry) => entry.mode === mode.index)),
      })),
      ...(hasEntwine
        ? [
            {
              id: "entwine",
              label: "Entwine (choose all)",
              ...(modes.entwinePrice
                ? {
                    cost: priceLabel(
                      {
                        kind: "impulse-cast",
                        spell: face.spell,
                        generic: modes.entwinePrice.generic,
                        required: modes.entwinePrice.required,
                        targetRequired: false,
                        targets: [],
                      },
                      initialCastDraft(face),
                    ),
                  }
                : {}),
              disabled: false,
            },
          ]
        : []),
    ];
    const select = (choice: string): ResolutionCastDraft => {
      if (choice === "entwine" && hasEntwine) {
        if (entwined) {
          return { ...draft, entwine: false, modes: [] };
        }
        return {
          ...draft,
          entwine: true,
          modes: modes.modes.map((mode) => {
            const existing = draft.modes.find((entry) => entry.mode === mode.index);
            return existing ?? { mode: mode.index, targets: [] };
          }),
        };
      }
      return {
        ...draft,
        entwine: false,
        modes: toggledMode(
          { ...modes, kind: "trigger-modes", distinctTargets: false },
          multi && !entwined ? draft.modes : [],
          Number(choice),
        ),
      };
    };
    const onRemove = repeat
      ? (choice: string) => edit({ ...draft, modes: removedMode(draft.modes, Number(choice)) })
      : undefined;
    const enabled = draft.modes.length >= minModes && draft.modes.length <= maxModes;
    if (snapshot.turn) return rail({
      title, choices, picked: selected, pickedCount: draft.modes.length, maximum: maxModes, onRemove,
      onChoose: choice => {
        if (multi || choice !== selected[0]) edit(select(choice));
      },
      enabled, confirm: () => advance(draft),
    });
    return panel(
      <DecisionStage
        {...shared}
        key={key}
        title={title}
        selected={selected}
        choices={choices}
        onChoose={choice => multi ? edit(select(choice)) : advance(select(choice))}
        onRemove={onRemove}
        next={multi ? { enabled, onActivate: () => advance(draft) } : null}
      />,
    );
  }
  const picker = resolutionTargets(face, draft);
  if (typeof stage === "object" && "row" in stage && picker) {
    const { domain, selection, update } = picker;
    const view = targetListView(domain, selection);
    const index = stage.row;
    const row = view.rows[index]!;
    const chosen = view.chosen[index]!;
    // Keep a complete, keyboard-accessible list when the board cannot expose every option.
    if (
      !snapshot.turn ||
      view.rows.some((entry) =>
        entry.targets.some((t) => !reachableTarget(source, t)),
      )
    ) {
      return panel(
        <TargetList
          key={key}
          domain={domain}
          initial={selection}
          kind={decision.kind}
          subject={decision.subjectLabel}
          pending={pending}
          onBack={back}
          labelOf={describe}
          face={card}
          nameOf={(handle) => faceOf(handle)?.name ?? "Card"}
          seatNameOf={(seat) => seatNames.get(seat) ?? "Player"}
          onChoose={(reply) => {
            if (reply.kind !== "target-list" || !reply.slotTargets) return;
            const next = update(reply.slotTargets, reply.targetDivision ?? []);
            const payment = resolutionStages(face, next).indexOf("payment");
            if (payment >= 0)
              setProgress({ ...current, draft: next, step: payment, previous: null });
            else if (castFaceReady(face, next))
              send(castFaceReply(face, next, pool, variant, [], restricted));
          }}
        />,
      );
    }
    const put = (picks: typeof selection) => {
      if (pending) return;
      const next = targetListView(domain, picks);
      edit(update(next.chosen, next.shares));
    };
    const press = (target: PlayerTarget) => {
      if (
        pending ||
        !row.targets.some(
          (item) => playerTargetKey(item) === playerTargetKey(target),
        )
      )
        return false;
      const next = toggleTargetRow(domain, selection, index, target);
      if (
        row.minimum === 1 &&
        row.maximum === 1 &&
        next.chosen[index]?.length === 1
      ) {
        const picked = targetListView(domain, next);
        advance(update(picked.chosen, picked.shares));
      } else put(next);
      return true;
    };
    const locked = view.chosen.slice(0, index + 1).flat();
    const { marks, seatMarks } = castMarks(face.spell, locked, row.targets, []);
    const last = !sequence
      .slice(step + 1)
      .some((item) => typeof item === "object" && "row" in item);
    const complete =
      chosen.length >= row.minimum &&
      chosen.length <= row.maximum &&
      (!last || (!!view.reply && castFaceReady(face, draft))) &&
      (row.divisionTotal === undefined || !chosen.length || !view.left);
    const seat = row.perPlayerSeatId && seatNames.get(row.perPlayerSeatId);
    const dividing = row.divisionTotal !== undefined && view.divided.length > 0;
    const text = [
      seat,
      "Choose " +
        range(row.minimum, row.maximum) +
        (row.maximum === 1 ? " target" : " targets"),
      view.rows.length > 1 && `${index + 1}/${view.rows.length}`,
      dividing && `Divide ${view.total} · ${view.left} left`,
    ]
      .filter(Boolean)
      .join(" · ");
    return {
      activeSource: face.spell,
      cancel: back,
      lockedTargets: locked,
      sourceFace: {
        source: face.spell,
        face: card ?? { name: "Spell" },
        highlights: [],
        links: [],
      },
      showCursorArrow: chosen.length < row.maximum,
      prompt: { kind: "target", text },
      ...(row.divisionTotal !== undefined && {
        controls: <CastAllocation assigned={divisionAmount(BigInt(view.total) - BigInt(view.left))} total={view.total} cost={priceLabel(face, draft)} />,
      }),
      targetSeats: new Set(
        row.targets.flatMap((t) => (t.kind === "seat" ? [t.seatId] : [])),
      ),
      chooseSeat: (seatId) => press({ kind: "seat", seatId }),
      stackTargets: new Set(
        row.targets.flatMap((t) => (t.kind === "stack" ? [t.handle] : [])),
      ),
      chooseStack: (handle) => press({ kind: "stack", handle }),
      pills: dividing
        ? view.divided.map((target, i) => {
            const amount = view.shares[i]!;
            const adjust = (delta: number) => () =>
              put({
                chosen: view.chosen,
                shares: view.shares.map((n, j) => (i === j ? divisionAmount(BigInt(n) + BigInt(delta)) : n)),
              });
            return {
              key: playerTargetKey(target),
              anchor: anchorOf(target),
              name: describe(target),
              amount,
              ...(!pending && BigInt(view.total) >= 100n ? {
                setAmount: (text: string) => {
                  const next = setDivisionShare(view.total, view.shares, i, text);
                  if (next) put({ chosen: view.chosen, shares: next });
                },
              } : {}),
              minus: !pending && BigInt(amount) > 1n ? adjust(-1) : null,
              plus: !pending && BigInt(view.left) > 0n ? adjust(1) : null,
            };
          })
        : [],
      ui: {
        marks,
        seatMarks,
        lines: [],
        status:
          row.divisionTotal === undefined &&
          (row.maximum !== 1 || row.minimum === 0 || view.rows.length > 1)
            ? text
            : null,
        onCard: (obj) => press({ kind: "object", handle: obj.handle }),
        onSeat: (seatId) => press({ kind: "seat", seatId }),
        primary: {
          label: step + 1 < sequence.length ? "Continue" : "Confirm",
          pending,
          disabled: !complete,
          onActivate: () => {
            if (complete) advance(draft);
          },
        },
        secondary: { label: current.previous ? "Undo" : "Back", disabled: pending, onActivate: undo },
      },
    };
  }
  const sources = resolutionManaOptions(availableBattlefieldManaSources(snapshot));
  const taps = current.taps.flatMap(id => sources.find(option => option.id === id) ?? []);
  const reply = castFaceReply(face, draft, pool, variant, taps, restricted);
  const paid = !!("payment" in reply && reply.payment);
  const cost = priceLabel(face, draft);
  const ready = paid && castFaceReady(face, draft) && taps.length === current.taps.length;
  const chooseMana = (choice: string) => {
    if (pending) return;
    setProgress({
      ...current,
      manaSource: null,
      previous: { ...current, manaSource: null },
      taps: toggleResolutionMana(sources, current.taps, choice),
    });
  };
  const rows = sources.map(option => ({
    id: option.id,
    source: option.source,
    label: option.label,
    cost: option.output.produces
      .map(item => mana(item.color, Number(item.amount)))
      .join(" "),
  }));
  // These are prospective taps, sent together with the cast. Never activate
  // a permanent separately while a resolving decision owns the table.
  if (snapshot.turn) {
    const locked = picker?.selection.chosen.flat() ?? [];
    if (current.manaSource) {
      const { handle, output } = current.manaSource;
      const choices = rows.filter(row => row.source === handle);
      const selected = choices.find(row => row.id === output);
      return rail({
        title: "Choose mana", choices, locked,
        picked: selected ? [selected.id] : [],
        onChoose: output => {
          if (!pending) setProgress({ ...current, manaSource: { handle, output } });
        },
        enabled: !!selected,
        confirm: () => { if (selected) chooseMana(selected.id); },
        close: () => { if (!pending) setProgress({ ...current, manaSource: null }); },
      });
    }
    const { marks, seatMarks } = castMarks(face.spell, locked, [], []);
    for (const row of rows) marks.set(row.source, "teal");
    for (const tap of taps) marks.set(tap.source, "gold");
    return {
      activeSource: face.spell,
      cancel: back,
      lockedTargets: locked,
      sourceFace: {
        source: face.spell,
        face: card ?? { name: "Spell" },
        highlights: [],
        links: [],
      },
      prompt: { kind: "payment", cost },
      ui: {
        marks, seatMarks, lines: [],
        status: paid ? null : sources.length ? "Choose mana sources" : "Not enough mana",
        layout: "payment",
        onCard: ({handle}) => {
          if (pending) return false;
          const available = rows.filter(row => row.source === handle);
          const active = taps.find(tap => tap.source === handle);
          if (!available.length) return false;
          if (active) chooseMana(active.id);
          else if (available.length === 1) chooseMana(available[0]!.id);
          else setProgress({ ...current, manaSource: { handle } });
          return true;
        },
        onSeat: () => false,
        primary: {
          label: "Pay",
          pending,
          disabled: !ready,
          onActivate: () => { if (ready) send(reply); },
        },
        secondary: { label: current.previous ? "Undo" : "Back", disabled: pending, onActivate: undo },
      },
    };
  }
  return panel(
    <DecisionStage
      {...shared}
      key={key}
      title={paid || sources.length ? "Pay to cast" : "Not enough mana"}
      details={<CastTotal cost={cost} />}
      choices={rows}
      selected={current.taps}
      onChoose={chooseMana}
      next={{ enabled: ready, onActivate: () => { if (ready) send(reply); } }}
    />,
  );
}
