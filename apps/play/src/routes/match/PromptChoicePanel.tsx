import { DecisionAllocation } from "./DecisionAllocation";
import { useState, type ReactElement } from "react";
import {
  DecisionStage,
  DecisionWorkspace,
  type ChoiceFace,
} from "./DecisionStage";
import { useDecisionHistory } from "./use-decision-history";
import { namePromptTitle } from "../../match/decision-display";
import { CardNamePrompt } from "./DecisionOptions";
import {
  NumberChoice,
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
  type PromptPartitionDraft,
} from "../../match/decision-drafts";

import * as p from "./prompt-choice.css";
import { secretCandidate, type ViewerFace } from "../../match/decision-display";
import { canSelectObject, selectionRules } from "../../match/object-selection";
import { promptModeLabels } from "../../match/cast-mode-labels";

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

  const [selectedHandles, setSelectedHandles, undoHandles] = useDecisionHistory<string[]>(() => []);
  const [selectedSeats, setSelectedSeats, undoSeats] = useDecisionHistory<string[]>(() => []);
  const [selectedTargets, setSelectedTargets, undoTargets] = useDecisionHistory<PlayerTarget[]>(() => []);
  const [selectedOptions, setSelectedOptions, undoOptions] = useDecisionHistory<string[]>(() => []);
  const [numberDraft, setNumberDraft] = useState<string>(() =>
    prompt.kind === "number" ? prompt.minimum : "0",
  );
  const [textDraft, setTextDraft] = useState<string>("");
  const [partitionDraft, setPartitionDraft, undoPartition] = useDecisionHistory<PromptPartitionDraft>(
    () =>
      prompt.kind === "partition" ? initialPromptPartitionDraft(prompt) : {},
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
        if (prompt.perPlayerSeatId) return seatNameOf(prompt.perPlayerSeatId);
        return `Choose ${rangeText(prompt.minimum, prompt.maximum)} ${prompt.maximum === 1 ? "option" : "options"}`;
      case "number":
        return `Choose a number (${prompt.minimum} to ${prompt.maximum})`;
      case "card-name":
        if (prompt.nameFilter) return namePromptTitle(prompt.nameFilter);
        return prompt.creatureOnly ? "Name a creature card" : prompt.nonlandOnly ? "Name a nonland card" : "Name a card";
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

  // Choosing one thing is undone by choosing another, so only longer picks offer Undo.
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
        {...(max > 1 && { onUndo: undoHandles })}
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
                cardKey={handle}
                orderPosition={index}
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
        {...(prompt.maximum > 1 && { onUndo: undoSeats })}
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
    const modes = domain.category === "modal"
      ? promptModeLabels(face?.rulesText, prompt.options)
      : null;
    const step = (id: string, delta: 1 | -1) =>
      setSelectedOptions((curr) => promptOptionsStep(prompt, curr, id, delta));
    return (
      <DecisionStage
        {...props}
        title={badge ? badge + " · " + title : title}
        choices={prompt.options.map((o, i) => ({
          id: o.handle,
          label: modes?.[i] ?? o.label,
          disabled:
            selectedOptions.length >= prompt.maximum &&
            (prompt.allowRepeat ||
              (prompt.maximum > 1 && !selectedOptions.includes(o.handle))),
        }))}
        {...((prompt.maximum > 1 || prompt.allowRepeat) && { onUndo: undoOptions })}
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
    return <CardNamePrompt {...props} nonlandOnly={prompt.nonlandOnly}
      creatureOnly={prompt.creatureOnly ?? false} nameFilter={prompt.nameFilter} onChoose={onChoose} />;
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
              ? ". Choose a different artist."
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
            title={"Pile " + (i + 1)}
          >
            {pile.length
              ? pile.map((handle, cardIdx) => (
                  <DecisionCardChoice
                    key={handle}
                    cardKey={handle}
                    orderPosition={cardIdx}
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
        {...(max > 1 && { onUndo: undoTargets })}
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
  return (
    <DecisionAllocation
      {...props}
      total={prompt.total}
      remaining={draft => promptDistributeLeft(prompt, draft)}
      ready={draft => promptDistributeReady(prompt, draft)}
      confirm={draft => onChoose(promptDistributeReply(prompt, draft))}
      rows={prompt.candidates.map(handle => ({
        id: handle,
        label: nameOf(handle),
        maximum: prompt.total,
        step: (draft, delta) => promptDistributeStep(prompt, draft, handle, delta),
      }))}
    >
      {context}
    </DecisionAllocation>
  );
}
