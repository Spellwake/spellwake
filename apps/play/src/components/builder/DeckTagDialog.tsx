import { useState } from "react";
import { ActionButton, Dialog, TextField } from "@spellwake/ui";
import { Check, Minus } from "@spellwake/ui/icons";
import { tagKey, type DeckTags } from "../../data/deck-tags";
import type { DeckLine } from "../../data/deck-draft";
import * as b from "./deck-board.css";

export function DeckTagDialog({
  tags,
  lines,
  close,
  apply,
}: {
  tags: DeckTags;
  lines: DeckLine[];
  close: () => void;
  apply: (remove: string[], add: string[]) => void;
}) {
  const [changes, setChanges] = useState(new Map<string, boolean>());
  const [text, setText] = useState("");
  const options = [...new Set(Object.values(tags).flat())].sort();
  const typed = text
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean)
    .map(
      (name) =>
        options.find((opt) => opt.toLowerCase() === name.toLowerCase()) ?? name,
    );
  const tooLong = typed.some((tag) => tag.length > 40);
  const submit = () => {
    if (tooLong) return;
    const add = new Set(typed);
    const remove: string[] = [];
    for (const [tag, on] of changes) {
      if (on) add.add(tag);
      else remove.push(tag);
    }
    apply(remove, [...add]);
  };
  return (
    <Dialog
      open
      title="Edit tags"
      subtitle={
        lines.length === 1 ? (lines[0]?.name ?? "") : `${lines.length} selected`
      }
      size="compact"
      onClose={close}
      actions={
        <>
          <ActionButton onClick={close}>Cancel</ActionButton>
          <ActionButton emphasis="primary" disabled={tooLong} onClick={submit}>
            Apply
          </ActionButton>
        </>
      }
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <TextField
          label="Add tags"
          placeholder="Ramp, Draw, Interaction"
          value={text}
          onValueChange={setText}
        />
        {tooLong && <p role="alert">Use at most 40 characters per tag.</p>}
        {options.length > 0 && (
          <div className={b.tags}>
            {options.map((tag) => {
              const count = lines.filter((line) =>
                tags[tagKey(line)]?.includes(tag),
              ).length;
              const on =
                changes.get(tag) ??
                (count === lines.length ? true : count ? "mixed" : false);
              return (
                <ActionButton
                  key={tag}
                  treatment="compact-form"
                  aria-pressed={on}
                  icon={on === "mixed" ? <Minus /> : on ? <Check /> : undefined}
                  type="button"
                  onClick={() =>
                    setChanges(new Map(changes).set(tag, on !== true))
                  }
                >
                  {tag}
                </ActionButton>
              );
            })}
          </div>
        )}
        <p className={b.note}>
          Group cards by role, like Ramp or Removal. Separate multiple tags with
          commas. Tags stay on this device when you save the deck.
        </p>
      </form>
    </Dialog>
  );
}
