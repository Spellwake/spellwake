import { useState, type ReactElement } from "react";
import { Check, Minus, Plus } from "@spellwake/ui/icons";
import { ActionButton, TextField } from "@spellwake/ui";
import {
  playerTargetKey,
  type PlayerChoice,
  type PlayerDecision,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  initialPromptPartitionDraft,
  promptCardNameReady,
  promptCardNameReply,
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
import * as s from "./match.css";
import * as p from "./prompt-choice.css";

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
  subject,
  nameOf,
  labelOf,
  seatNameOf,
  pending,
  onChoose,
}: {
  domain: PromptDomain;
  subject: string | undefined;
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
  const [partitionDraft, setPartitionDraft] = useState<PromptPartitionDraft>(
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
        return `Choose ${rangeText(min, max)} ${max === 1 ? "card" : "cards"}`;
      }
      case "players":
        return `Choose ${rangeText(prompt.minimum, prompt.maximum)} ${prompt.maximum === 1 ? "player" : "players"}`;
      case "options":
        return `Choose ${rangeText(prompt.minimum, prompt.maximum)} ${prompt.maximum === 1 ? "option" : "options"}`;
      case "number":
        return `Choose a number (${prompt.minimum} to ${prompt.maximum})`;
      case "card-name":
        return prompt.nonlandOnly
          ? "Name a nonland card"
          : "Name a card";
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

  const renderHeader = () => (
    <div className={p.header}>
      <p className={s.decisionTitle}>
        {title}
        {subject ? ` · ${subject}` : ""}
      </p>
      {badge && (
        <span className={p.categoryBadge} data-category={domain.category}>
          {badge}
        </span>
      )}
    </div>
  );

  if (prompt.kind === "objects") {
    const max = Number(prompt.maximum);
    const ready = promptObjectsReady(prompt, selectedHandles);
    return (
      <div className={s.decisionCard} role="region" aria-label={title}>
        {renderHeader()}
        {prompt.hidden && (
          <p className={p.promptHint}>Hidden candidates</p>
        )}
        <div className={s.decisionRow}>
          {prompt.candidates.map((handle, index) => {
            const active = selectedHandles.includes(handle);
            const label = prompt.hidden
              ? `Hidden card ${index + 1}`
              : nameOf(handle);
            return (
              <ActionButton
                key={handle}
                aria-pressed={active}
                {...(active ? { icon: <Check /> } : {})}
                disabled={
                  pending ||
                  (!active && max > 1 && selectedHandles.length >= max)
                }
                onClick={() =>
                  setSelectedHandles((curr) =>
                    promptObjectsToggle(prompt, curr, handle),
                  )
                }
              >
                {label}
              </ActionButton>
            );
          })}
        </div>
        <div className={s.decisionRow}>
          <ActionButton
            emphasis="primary"
            disabled={pending || !ready}
            onClick={() => onChoose(promptObjectsReply(selectedHandles))}
          >
            {selectedHandles.length === 0
              ? "Choose none"
              : `Confirm (${selectedHandles.length})`}
          </ActionButton>
        </div>
      </div>
    );
  }

  if (prompt.kind === "players") {
    const ready = promptPlayersReady(prompt, selectedSeats);
    return (
      <div className={s.decisionCard} role="region" aria-label={title}>
        {renderHeader()}
        <div className={s.decisionRow}>
          {prompt.seats.map((seatId) => {
            const active = selectedSeats.includes(seatId);
            return (
              <ActionButton
                key={seatId}
                aria-pressed={active}
                {...(active ? { icon: <Check /> } : {})}
                disabled={
                  pending ||
                  (!active &&
                    prompt.maximum > 1 &&
                    selectedSeats.length >= prompt.maximum)
                }
                onClick={() =>
                  setSelectedSeats((curr) =>
                    promptPlayersToggle(prompt, curr, seatId),
                  )
                }
              >
                {seatNameOf(seatId)}
              </ActionButton>
            );
          })}
        </div>
        <div className={s.decisionRow}>
          <ActionButton
            emphasis="primary"
            disabled={pending || !ready}
            onClick={() => onChoose(promptPlayersReply(selectedSeats))}
          >
            {selectedSeats.length === 0
              ? "Choose none"
              : `Confirm (${selectedSeats.length})`}
          </ActionButton>
        </div>
      </div>
    );
  }

  if (prompt.kind === "options") {
    const singleImmediate =
      prompt.minimum === 1 && prompt.maximum === 1 && !prompt.allowRepeat;
    const ready = promptOptionsReady(prompt, selectedOptions);
    return (
      <div className={s.decisionCard} role="region" aria-label={title}>
        {renderHeader()}
        {singleImmediate ? (
          <div className={s.decisionRow}>
            {prompt.options.map((opt) => (
              <ActionButton
                key={opt.handle}
                disabled={pending}
                onClick={() => onChoose(promptOptionsReply([opt.handle]))}
              >
                {opt.label}
              </ActionButton>
            ))}
          </div>
        ) : prompt.allowRepeat ? (
          <>
            {prompt.options.map((opt) => {
              const count = selectedOptions.filter(
                (h) => h === opt.handle,
              ).length;
              return (
                <div
                  key={opt.handle}
                  className={s.decisionRow}
                  role="group"
                  aria-label={opt.label}
                >
                  <span className={s.decisionLabel}>{opt.label}</span>
                  <span className={s.decisionControls}>
                    <ActionButton
                      aria-label={`One fewer: ${opt.label}`}
                      icon={<Minus />}
                      disabled={pending || count <= 0}
                      onClick={() =>
                        setSelectedOptions((curr) =>
                          promptOptionsStep(prompt, curr, opt.handle, -1),
                        )
                      }
                    />
                    <span className={s.decisionAmount} aria-live="polite">
                      {count}
                    </span>
                    <ActionButton
                      aria-label={`One more: ${opt.label}`}
                      icon={<Plus />}
                      disabled={
                        pending || selectedOptions.length >= prompt.maximum
                      }
                      onClick={() =>
                        setSelectedOptions((curr) =>
                          promptOptionsStep(prompt, curr, opt.handle, 1),
                        )
                      }
                    />
                  </span>
                </div>
              );
            })}
            <div className={s.decisionRow}>
              <ActionButton
                emphasis="primary"
                disabled={pending || !ready}
                onClick={() => onChoose(promptOptionsReply(selectedOptions))}
              >
                Confirm ({selectedOptions.length})
              </ActionButton>
            </div>
          </>
        ) : (
          <>
            <div className={s.decisionRow}>
              {prompt.options.map((opt) => {
                const active = selectedOptions.includes(opt.handle);
                return (
                  <ActionButton
                    key={opt.handle}
                    aria-pressed={active}
                    {...(active ? { icon: <Check /> } : {})}
                    disabled={
                      pending ||
                      (!active &&
                        prompt.maximum > 1 &&
                        selectedOptions.length >= prompt.maximum)
                    }
                    onClick={() =>
                      setSelectedOptions((curr) =>
                        promptOptionsToggle(prompt, curr, opt.handle),
                      )
                    }
                  >
                    {opt.label}
                  </ActionButton>
                );
              })}
            </div>
            <div className={s.decisionRow}>
              <ActionButton
                emphasis="primary"
                disabled={pending || !ready}
                onClick={() => onChoose(promptOptionsReply(selectedOptions))}
              >
                {selectedOptions.length === 0
                  ? "Choose none"
                  : `Confirm (${selectedOptions.length})`}
              </ActionButton>
            </div>
          </>
        )}
      </div>
    );
  }

  if (prompt.kind === "number") {
    const ready = promptNumberReady(prompt, numberDraft);
    const min = Number(prompt.minimum);
    const max = Number(prompt.maximum);
    return (
      <div className={s.decisionCard} role="region" aria-label={title}>
        {renderHeader()}
        <div className={s.decisionRow}>
          <TextField
            label="Chosen number"
            hideLabel
            type="number"
            treatment="compact-form"
            min={Number.isSafeInteger(min) ? min : undefined}
            max={Number.isSafeInteger(max) ? max : undefined}
            value={numberDraft}
            onValueChange={setNumberDraft}
            style={{ width: 112 }}
          />
          <ActionButton
            emphasis="primary"
            disabled={pending || !ready}
            onClick={() => onChoose(promptNumberReply(numberDraft))}
          >
            Confirm
          </ActionButton>
        </div>
      </div>
    );
  }

  if (prompt.kind === "card-name") {
    const ready = promptCardNameReady(textDraft);
    return (
      <div className={s.decisionCard} role="region" aria-label={title}>
        {renderHeader()}
        <div className={s.decisionRow}>
          <TextField
            label="Card name"
            hideLabel
            treatment="compact-form"
            placeholder={
              prompt.nonlandOnly ? "Enter a nonland card name" : "Enter a card name"
            }
            value={textDraft}
            onValueChange={setTextDraft}
          />
          <ActionButton
            emphasis="primary"
            disabled={pending || !ready}
            onClick={() => onChoose(promptCardNameReply(textDraft))}
          >
            Confirm
          </ActionButton>
        </div>
      </div>
    );
  }

  if (
    prompt.kind === "text" ||
    prompt.kind === "artist" ||
    prompt.kind === "artist-excluding"
  ) {
    const ready = promptTextReady(prompt, textDraft);
    const matchesExcluded =
      prompt.kind === "artist-excluding" &&
      textDraft.trim().length > 0 &&
      textDraft.trim().toLowerCase() === prompt.excluded.trim().toLowerCase();
    return (
      <div className={s.decisionCard} role="region" aria-label={title}>
        {renderHeader()}
        {prompt.kind === "text" && (
          <p className={p.promptCopy}>{prompt.prompt}</p>
        )}
        {prompt.kind === "artist-excluding" && (
          <p className={p.promptHint}>
            Excluded artist: {prompt.excluded}
            {matchesExcluded ? " — choose a different artist" : ""}
          </p>
        )}
        <div className={s.decisionRow}>
          <TextField
            label={prompt.kind === "text" ? "Your answer" : "Artist name"}
            hideLabel
            treatment="compact-form"
            placeholder={
              prompt.kind === "text" ? "Enter response" : "Enter artist name"
            }
            value={textDraft}
            onValueChange={setTextDraft}
          />
          <ActionButton
            emphasis="primary"
            disabled={pending || !ready}
            onClick={() => onChoose(promptTextReply(textDraft))}
          >
            Confirm
          </ActionButton>
        </div>
      </div>
    );
  }

  if (prompt.kind === "partition") {
    const piles = promptPartitionPiles(prompt, partitionDraft);
    const ready = promptPartitionReady(prompt, partitionDraft);
    return (
      <div className={s.decisionCard} role="region" aria-label={title}>
        {renderHeader()}
        <div className={p.pileSummary}>
          {piles.map((pile, index) => (
            <span key={index}>
              Pile {index + 1}: {pile.length}
            </span>
          ))}
          {prompt.minPerPile > 0 && (
            <span>(min {prompt.minPerPile} per pile)</span>
          )}
        </div>
        <ol className={s.decisionList}>
          {prompt.candidates.map((handle) => {
            const assigned = partitionDraft[handle] ?? 0;
            const name = nameOf(handle);
            return (
              <li key={handle} className={s.decisionRow}>
                <span className={s.decisionLabel}>{name}</span>
                <span className={s.decisionControls}>
                  {Array.from({ length: prompt.pileCount }, (_, pileIndex) => {
                    const active = assigned === pileIndex;
                    return (
                      <ActionButton
                        key={pileIndex}
                        treatment="compact-form"
                        aria-pressed={active}
                        {...(active ? { icon: <Check /> } : {})}
                        disabled={pending}
                        onClick={() =>
                          setPartitionDraft((curr) =>
                            promptPartitionAssign(
                              prompt,
                              curr,
                              handle,
                              pileIndex,
                            ),
                          )
                        }
                      >
                        Pile {pileIndex + 1}
                      </ActionButton>
                    );
                  })}
                </span>
              </li>
            );
          })}
        </ol>
        <div className={s.decisionRow}>
          <ActionButton
            emphasis="primary"
            disabled={pending || !ready}
            onClick={() =>
              onChoose(promptPartitionReply(prompt, partitionDraft))
            }
          >
            Confirm piles
          </ActionButton>
        </div>
      </div>
    );
  }

  if (prompt.kind === "targets") {
    const max = Number(prompt.maximum);
    const ready = promptTargetsReady(prompt, selectedTargets);
    return (
      <div className={s.decisionCard} role="region" aria-label={title}>
        {renderHeader()}
        <div className={s.decisionRow}>
          {prompt.candidates.map((target) => {
            const key = playerTargetKey(target);
            const active = selectedTargets.some(
              (item) => playerTargetKey(item) === key,
            );
            return (
              <ActionButton
                key={key}
                aria-pressed={active}
                {...(active ? { icon: <Check /> } : {})}
                disabled={
                  pending ||
                  (!active && max > 1 && selectedTargets.length >= max)
                }
                onClick={() =>
                  setSelectedTargets((curr) =>
                    promptTargetsToggle(prompt, curr, target),
                  )
                }
              >
                {labelOf(target)}
              </ActionButton>
            );
          })}
        </div>
        <div className={s.decisionRow}>
          <ActionButton
            emphasis="primary"
            disabled={pending || !ready}
            onClick={() => onChoose(promptTargetsReply(selectedTargets))}
          >
            {selectedTargets.length === 0
              ? "Choose none"
              : `Confirm (${selectedTargets.length})`}
          </ActionButton>
        </div>
      </div>
    );
  }

  // prompt.kind === "distribute"
  const left = promptDistributeLeft(prompt, distributeDraft);
  const ready = promptDistributeReady(prompt, distributeDraft);
  return (
    <div className={s.decisionCard} role="region" aria-label={title}>
      {renderHeader()}
      {prompt.candidates.map((handle) => {
        const value = distributeDraft[handle] ?? 0;
        const name = nameOf(handle);
        return (
          <div
            key={handle}
            className={s.decisionRow}
            role="group"
            aria-label={name}
          >
            <span className={s.decisionLabel}>{name}</span>
            <span className={s.decisionControls}>
              <ActionButton
                aria-label={`One fewer: ${name}`}
                icon={<Minus />}
                disabled={pending || value <= 0}
                onClick={() =>
                  setDistributeDraft((curr) =>
                    promptDistributeStep(prompt, curr, handle, -1),
                  )
                }
              />
              <span className={s.decisionAmount} aria-live="polite">
                {value} of {prompt.total}
              </span>
              <ActionButton
                aria-label={`One more: ${name}`}
                icon={<Plus />}
                disabled={pending || left <= 0}
                onClick={() =>
                  setDistributeDraft((curr) =>
                    promptDistributeStep(prompt, curr, handle, 1),
                  )
                }
              />
            </span>
          </div>
        );
      })}
      <div className={s.decisionRow}>
        <ActionButton
          emphasis="primary"
          disabled={pending || !ready}
          onClick={() =>
            onChoose(promptDistributeReply(prompt, distributeDraft))
          }
        >
          {left === 0 ? "Confirm" : `${left} left to assign`}
        </ActionButton>
      </div>
    </div>
  );
}
