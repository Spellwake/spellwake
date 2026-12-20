import { useState, type ReactElement } from "react";
import {
  DecisionStage,
  DecisionWorkspace,
  type ChoiceFace,
} from "./DecisionStage";
import { useDecisionHistory } from "./use-decision-history";
import { CardNamePrompt } from "./DecisionOptions";
import {
  AllocationTotal,
  NumberChoice,
  Stepper,
  DecisionCardChoice,
  CardZone,
} from "./DecisionCard";
import { TextField } from "@spellwake/ui";
import {
  playerTargetKey,
  type PlayerChoice,
  type PlayerDecision,
  type PlayerObject,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  initialPromptPartitionDraft,
  promptCategoryLabel,
  promptDistributeLeft,
  promptDistributeReady,
  promptDistributeReply,
  promptDistributeStep,
  promptNumberReady,
  promptNumberReply,
  promptObjectsReady,
  promptObjectsReply,
  promptObjectsToggle,
  promptOptionsReady,
  promptOptionsReply,
  promptOptionsStep,
  promptOptionsToggle,
  promptPartitionAssign,
  promptPartitionPiles,
  promptPartitionReady,
  promptPartitionReply,
  promptPlayersReady,
  promptPlayersReply,
  promptPlayersToggle,
  promptTargetsReady,
  promptTargetsReply,
  promptTargetsToggle,
  promptTextReady,
  promptTextReply,
  type PromptDistributeDraft,
  type PromptPartitionDraft,
} from "../../match/decision-drafts";

import * as p from "./prompt-choice.css";
import { secretCandidate, type ViewerFace } from "../../match/decision-display";
import { canSelectObject, selectionRules } from "../../match/object-selection";
import { printedModeLabels } from "../../match/cast-mode-labels";

type PromptDomain = Extract<
  PlayerDecision["domain"],
  { kind: "prompt-choice" }
>;

const rangeText = (least: number, most: number): string =>
  least === most
    ? String(most)
    : least === 0
      ? `up to ${most}`
      : `${least} to ${most}`;

export function PromptChoicePanel({
  domain,
  objects,
  face,
  cardFace,
  viewerFace,
  nameOf,
  labelOf,
  seatNameOf,
  pending,
  onChoose,
}: {
  domain: PromptDomain;
  objects: ReadonlyMap<string, PlayerObject>;
  face?: ChoiceFace | null | undefined;
  cardFace?: (handle: string) => ChoiceFace;
  viewerFace: (handle: string) => ViewerFace | null;
  nameOf: (handle: string) => string;
  labelOf: (target: PlayerTarget) => string;
  seatNameOf: (seatId: string) => string;
  pending: boolean;
  onChoose: (response: PlayerChoice) => void;
}): ReactElement {
  const prompt = domain.prompt;
  const badge = promptCategoryLabel(domain.category);

  const [selectedHandles, setSelectedHandles] = useState<string[]>([]);
  const [selectedSeats, setSelectedSeats] = useState<string[]>([]);
  const [selectedTargets, setSelectedTargets] = useState<PlayerTarget[]>([]);
  const [selectedOptions, setSelectedOptions] = useState<string[]>([]);
  const [numberDraft, setNumberDraft] = useState<string>(() =>
    prompt.kind === "number" ? prompt.minimum : "0",
  );
  const [textDraft, setTextDraft] = useState<string>("");
  const [partitionDraft, setPartitionDraft, undoPartition] = useDecisionHistory<PromptPartitionDraft>(
    () =>
      prompt.kind === "partition" ? initialPromptPartitionDraft(prompt) : {},
  );
  const [distributeDraft, setDistributeDraft] = useState<PromptDistributeDraft>(
    {},
  );

  const title = (() => {
    switch (prompt.kind) {
      case "objects": {
        const min = Number(prompt.minimum);
        const max = Number(prompt.maximum);
        // The candidate count can overstate the possible group size when
        // cards conflict. Only show a numerical limit if it narrows the offer.
        const unrestrictedCount = min === 0 && max > 1 && max >= prompt.candidates.length;
        if (unrestrictedCount && prompt.rules?.length) return "Choose any number of cards";
        return `Choose ${rangeText(min, max)} ${max === 1 ? "card" : "cards"}`;
      }
      case "players":
        return `Choose ${rangeText(prompt.minimum, prompt.maximum)} ${prompt.maximum === 1 ? "player" : "players"}`;
      case "options":
        return `Choose ${rangeText(prompt.minimum, prompt.maximum)} ${prompt.maximum === 1 ? "option" : "options"}`;
      case "number":
        return `Choose a number (${prompt.minimum} to ${prompt.maximum})`;
      case "card-name":
        return prompt.nonlandOnly ? "Name a nonland card" : "Name a card";
      case "text":
        return "Respond to prompt";
      case "artist":
      case "artist-excluding":
        return "Name an artist";
      case "partition":
        return `Divide into ${prompt.pileCount} piles`;
      case "distribute":
        return `Distribute ${prompt.total}`;
      case "targets": {
        const min = Number(prompt.minimum);
        const max = Number(prompt.maximum);
        return `Choose ${rangeText(min, max)} ${max === 1 ? "target" : "targets"}`;
      }
    }
  })();

  const props = { title, face, pending };
  const context = badge ? (
    <span className={p.categoryBadge} data-category={domain.category}>
      {badge}
    </span>
  ) : null;
  if (prompt.kind === "objects") {
    const max = Number(prompt.maximum);
    const rules = selectionRules(prompt, selectedHandles, objects);
    const hand = prompt.candidates.length > 0 &&
      prompt.candidates.every((handle) => viewerFace(handle)?.inHand);
    return (
      <DecisionWorkspace
        title={title}
        wide
        pending={pending}
        enabled={promptObjectsReady(prompt, selectedHandles) && rules.valid}
        confirmLabel={max > 1 && selectedHandles.length
          ? `Confirm (${selectedHandles.length})` : "Confirm"}
        onConfirm={() => onChoose(promptObjectsReply(selectedHandles))}
      >
        <CardZone hand={hand} title={rules.label || (prompt.hidden ? "Private choice" : context)}>
          {prompt.candidates.map((handle, index) => {
            const selected = selectedHandles.includes(handle);
            return (
              <DecisionCardChoice
                key={handle}
                hand={hand ? { slot: index, count: prompt.candidates.length } : undefined}
                face={
                  prompt.hidden
                    ? secretCandidate(viewerFace(handle), index)
                    : (cardFace?.(handle) ?? { name: nameOf(handle) })
                }
                selected={selected}
                disabled={
                  pending || !canSelectObject(prompt, selectedHandles, handle, objects)
                }
                onClick={() =>
                  setSelectedHandles((curr) =>
                    promptObjectsToggle(prompt, curr, handle),
                  )
                }
              />
            );
          })}
        </CardZone>
      </DecisionWorkspace>
    );
  }
  if (prompt.kind === "players") {
    return (
      <DecisionStage
        {...props}
        choices={prompt.seats.map((id) => ({
          id,
          label: seatNameOf(id),
          disabled:
            !selectedSeats.includes(id) &&
            prompt.maximum > 1 &&
            selectedSeats.length >= prompt.maximum,
        }))}
        selected={selectedSeats}
        onChoose={(id) =>
          setSelectedSeats((curr) => promptPlayersToggle(prompt, curr, id))
        }
        next={{
          enabled: promptPlayersReady(prompt, selectedSeats),
          onActivate: () => onChoose(promptPlayersReply(selectedSeats)),
        }}
      />
    );
  }
  if (prompt.kind === "options") {
    const modes = domain.category === "modal" && prompt.options.every((o, i) => o.label === "Mode " + (i + 1))
      ? printedModeLabels(face?.rulesText, prompt.options.map((_, index) => ({ index })))
      : null;
    const step = (id: string, delta: 1 | -1) =>
      setSelectedOptions((curr) => promptOptionsStep(prompt, curr, id, delta));
    return (
      <DecisionStage
        {...props}
        title={badge ? badge + " · " + title : title}
        choices={prompt.options.map((o, i) => ({
          id: o.handle,
          label: modes?.get(i) ?? o.label,
          disabled:
            selectedOptions.length >= prompt.maximum &&
            (prompt.allowRepeat ||
              (prompt.maximum > 1 && !selectedOptions.includes(o.handle))),
        }))}
        selected={selectedOptions}
        onChoose={(id) =>
          prompt.allowRepeat
            ? step(id, 1)
            : setSelectedOptions((curr) =>
                promptOptionsToggle(prompt, curr, id),
              )
        }
        onRemove={prompt.allowRepeat ? (id) => step(id, -1) : undefined}
        next={{
          enabled: promptOptionsReady(prompt, selectedOptions),
          onActivate: () => onChoose(promptOptionsReply(selectedOptions)),
        }}
      />
    );
  }
  if (prompt.kind === "number")
    return (
      <DecisionWorkspace
        {...props}
        enabled={promptNumberReady(prompt, numberDraft)}
        onConfirm={() => onChoose(promptNumberReply(numberDraft))}
      >
        {context}
        <NumberChoice
          label="Chosen number"
          value={numberDraft}
          minimum={prompt.minimum}
          maximum={prompt.maximum}
          onChange={setNumberDraft}
          disabled={pending}
        />
      </DecisionWorkspace>
    );
  if (prompt.kind === "card-name")
    return <CardNamePrompt {...props} nonlandOnly={prompt.nonlandOnly} onChoose={onChoose} />;
  if (
    prompt.kind === "text" ||
    prompt.kind === "artist" ||
    prompt.kind === "artist-excluding"
  ) {
    const label = prompt.kind === "text" ? "Your answer" : "Artist name";
    return (
      <DecisionWorkspace
        {...props}
        enabled={promptTextReady(prompt, textDraft)}
        onConfirm={() => onChoose(promptTextReply(textDraft))}
      >
        {context}
        {prompt.kind === "text" && (
          <p className={p.promptCopy}>{prompt.prompt}</p>
        )}
        {prompt.kind === "artist-excluding" && (
          <p className={p.promptHint}>
            Excluded artist: {prompt.excluded}
            {textDraft.trim().toLowerCase() ===
            prompt.excluded.trim().toLowerCase()
              ? " — choose a different artist"
              : ""}
          </p>
        )}
        <TextField
          label={label}
          hideLabel
          placeholder={label}
          disabled={pending}
          value={textDraft}
          onValueChange={setTextDraft}
        />
      </DecisionWorkspace>
    );
  }
  if (prompt.kind === "partition") {
    const piles = promptPartitionPiles(prompt, partitionDraft);
    return (
      <DecisionWorkspace
        title={
          title +
          (prompt.minPerPile ? " · Minimum " + prompt.minPerPile + " each" : "")
        }
        wide
        pending={pending}
        enabled={promptPartitionReady(prompt, partitionDraft)}
        onUndo={undoPartition}
        onConfirm={() => onChoose(promptPartitionReply(prompt, partitionDraft))}
      >
        {piles.map((pile, i) => (
          <CardZone
            key={i}
            zone={String(i)}
            title={"Pile " + (i + 1) + " · " + pile.length}
          >
            {pile.length
              ? pile.map((handle) => (
                  <DecisionCardChoice
                    key={handle}
                    face={cardFace?.(handle) ?? { name: nameOf(handle) }}
                    selected={false}
                    disabled={pending}
                    move={{
                      transfer: (zone) =>
                        setPartitionDraft((curr) =>
                          promptPartitionAssign(
                            prompt,
                            curr,
                            handle,
                            Number(zone),
                          ),
                        ),
                    }}
                    hint={"Move to pile " + (((i + 1) % piles.length) + 1)}
                    onClick={() =>
                      setPartitionDraft((curr) =>
                        promptPartitionAssign(
                          prompt,
                          curr,
                          handle,
                          (i + 1) % piles.length,
                        ),
                      )
                    }
                  />
                ))
              : "No cards"}
          </CardZone>
        ))}
      </DecisionWorkspace>
    );
  }
  if (prompt.kind === "targets") {
    const max = Number(prompt.maximum);
    const ids = selectedTargets.map(playerTargetKey);
    return (
      <DecisionStage
        {...props}
        choices={prompt.candidates.map((target) => ({
          id: playerTargetKey(target),
          label: labelOf(target),
          disabled:
            !ids.includes(playerTargetKey(target)) &&
            max > 1 &&
            ids.length >= max,
        }))}
        selected={ids}
        onChoose={(id) => {
          const target = prompt.candidates.find(
            (t) => playerTargetKey(t) === id,
          );
          if (target)
            setSelectedTargets((curr) =>
              promptTargetsToggle(prompt, curr, target),
            );
        }}
        next={{
          enabled: promptTargetsReady(prompt, selectedTargets),
          onActivate: () => onChoose(promptTargetsReply(selectedTargets)),
        }}
      />
    );
  }
  const left = promptDistributeLeft(prompt, distributeDraft);
  return (
    <DecisionWorkspace
      {...props}
      enabled={promptDistributeReady(prompt, distributeDraft)}
      onConfirm={() => onChoose(promptDistributeReply(prompt, distributeDraft))}
    >
      {context}
      {prompt.candidates.map((handle) => (
        <Stepper
          key={handle}
          label={nameOf(handle)}
          value={distributeDraft[handle] ?? 0}
          most={Number(prompt.total)}
          canAdd={left > 0}
          disabled={pending}
          onStep={(delta) =>
            setDistributeDraft((curr) =>
              promptDistributeStep(prompt, curr, handle, delta),
            )
          }
        />
      ))}
      <AllocationTotal
        assigned={Number(prompt.total) - left}
        total={Number(prompt.total)}
      />
    </DecisionWorkspace>
  );
}
