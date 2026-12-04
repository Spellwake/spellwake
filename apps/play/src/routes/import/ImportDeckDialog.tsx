import {
  useRef,
  useState,
  type DragEvent,
  type ReactElement,
} from "react";
import {
  ActionButton,
  Dialog,
  FeedbackMessages,
  TextField,
} from "@spellwake/ui";
import {
  DECK_FILE_TYPES,
  MAX_DECK_FILE_BYTES,
  deckTextFromFile,
  isDeckLink,
  normalizeDeckLink,
} from "../../data/deck-files";
import type { Outcome } from "../../decks/deck-sources";
import { useCommand, useNotice } from "../account/operation";
import * as s from "./import.css";

type SourceTab = "paste" | "link" | "file";
const TABS: readonly { value: SourceTab; label: string }[] = [
  { value: "paste", label: "Paste list" },
  { value: "link", label: "Link" },
  { value: "file", label: "File" },
];
const FILE_TYPES = DECK_FILE_TYPES.join(", ");
const PASTE_PLACEHOLDER = [
  "Paste your deck list…",
  "",
  "4 Lightning Bolt",
  "1x Sol Ring (CMM) 410",
  "2 Ponder [LRW]",
].join("\n");

/**
 * Import deck: a pasted list, a Moxfield/Archidekt link, or a file, made into
 * one saved deck that then opens in the builder. Each tab keeps what was
 * entered while the dialog is open; closing clears it all.
 */
export function ImportDeckDialog({
  onImport,
  onResolveLink,
  onClose,
}: {
  /** Imports a list. On success the caller opens the deck, which closes this. */
  onImport: (text: string, name?: string) => Promise<Outcome>;
  /** Resolves a public Moxfield or Archidekt deck link to plain-text deck intake. */
  onResolveLink: (
    url: string,
  ) => Promise<Outcome<{ name: string | null; text: string }>>;
  onClose: () => void;
}): ReactElement {
  const [tab, setTab] = useState<SourceTab>("paste");
  const [pasted, setPasted] = useState("");
  const [link, setLink] = useState("");
  const [file, setFile] = useState<{ name: string; text: string } | null>(null);
  const [problem, setProblem] = useState<{
    tab: SourceTab;
    text: string;
  } | null>(null);
  const [isOver, setIsOver] = useState(false);
  const chooser = useRef<HTMLInputElement>(null);
  const command = useCommand();
  const notice = useNotice();
  const { say } = notice;
  const isBusy = command.isBusy;
  const fieldProblem = problem?.tab === tab ? problem.text : null;

  const readFile = (chosen: File | undefined): void => {
    if (!chosen) return;
    setProblem(null);
    const extension = /\.[^.]+$/.exec(chosen.name.toLowerCase())?.[0] ?? "";
    if (
      !(DECK_FILE_TYPES as readonly string[]).includes(extension) ||
      chosen.size > MAX_DECK_FILE_BYTES
    ) {
      setFile(null);
      setProblem({ tab: "file", text: "Choose a .txt, .dek, or .cod file." });
      return;
    }
    void chosen
      .text()
      .then((contents) => {
        const read = deckTextFromFile(chosen.name, contents);
        if (read.status === "read")
          setFile({ name: chosen.name, text: read.text });
        else {
          setFile(null);
          setProblem({
            tab: "file",
            text: "Choose a .txt, .dek, or .cod file.",
          });
        }
      })
      .catch(() => say("Couldn’t import deck."));
  };

  const submit = (): void => {
    if (isBusy) return;
    setProblem(null);
    notice.clear();
    if (tab === "link") {
      if (!isDeckLink(link)) {
        setProblem({ tab, text: "Use a Moxfield or Archidekt deck link." });
        return;
      }
      const targetUrl = normalizeDeckLink(link);
      say("Importing deck…", "working");
      void command
        .run(async () => {
          const resolved = await onResolveLink(targetUrl);
          if (resolved.status === "fail") return resolved;
          return onImport(
            resolved.value.text,
            resolved.value.name ?? undefined,
          );
        })
        .then((outcome) => {
          if (outcome?.status === "fail") say(outcome.message);
          else notice.clear();
        });
      return;
    }
    let text: string;
    if (tab === "paste") {
      if (pasted.trim() === "") {
        setProblem({ tab, text: "Paste a deck list." });
        return;
      }
      text = pasted;
    } else {
      if (!file) {
        setProblem({ tab, text: "Choose a .txt, .dek, or .cod file." });
        return;
      }
      text = file.text;
    }
    say("Importing deck…", "working");
    void command
      .run(() => onImport(text))
      .then((outcome) => {
        if (outcome?.status === "fail") say(outcome.message);
        else notice.clear();
      });
  };

  const onDrop = (event: DragEvent<HTMLDivElement>): void => {
    event.preventDefault();
    setIsOver(false);
    if (!isBusy) readFile(event.dataTransfer.files[0]);
  };

  return (
    <Dialog
      open
      title="Import deck"
      className={s.shell}
      busy={isBusy}
      onClose={onClose}
      actions={
        <>
          <ActionButton
            className={s.action}
            disabled={isBusy}
            onClick={onClose}
          >
            Cancel
          </ActionButton>
          <ActionButton
            className={s.action}
            emphasis="primary"
            aria-busy={isBusy || undefined}
            onClick={submit}
          >
            Import deck
          </ActionButton>
        </>
      }
    >
      <div className={s.body} data-import-source={tab}>
        <div className={s.tabBar} role="tablist" aria-label="Deck source">
          {TABS.map(({ value, label }) => {
            const active = tab === value;
            return (
              <button
                key={value}
                type="button"
                role="tab"
                aria-selected={active}
                disabled={isBusy}
                className={s.tabButton}
                onClick={() => {
                  if (!isBusy) setTab(value);
                }}
              >
                {label}
              </button>
            );
          })}
        </div>

        <div className={s.panel} role="tabpanel" inert={isBusy || undefined}>
          {tab === "paste" && (
            <textarea
              id="import-deck-list"
              aria-label="Deck list"
              className={s.list}
              value={pasted}
              placeholder={PASTE_PLACEHOLDER}
              spellCheck={false}
              aria-invalid={fieldProblem ? true : undefined}
              aria-describedby={
                fieldProblem ? "import-deck-problem" : undefined
              }
              data-autofocus=""
              onChange={(event) => {
                setPasted(event.currentTarget.value);
                setProblem(null);
              }}
            />
          )}
          {tab === "link" && (
            <form
              className={s.linkForm}
              noValidate
              onSubmit={(event) => {
                event.preventDefault();
                submit();
              }}
            >
              <TextField
                label="Deck URL"
                type="url"
                inputMode="url"
                autoComplete="off"
                spellCheck={false}
                placeholder="moxfield.com/decks/… or archidekt.com/decks/…"
                value={link}
                onValueChange={(nextValue) => {
                  setLink(nextValue);
                  setProblem(null);
                }}
                {...(fieldProblem
                  ? { error: fieldProblem }
                  : { hint: "Supports public Moxfield and Archidekt deck links" })}
              />
            </form>
          )}
          {tab === "file" && (
            <div
              className={s.drop}
              data-over={isOver}
              aria-invalid={fieldProblem ? true : undefined}
              onDragOver={(event) => {
                event.preventDefault();
                if (!isBusy) setIsOver(true);
              }}
              onDragLeave={() => setIsOver(false)}
              onDrop={onDrop}
            >
              <p className={s.dropTitle}>
                {file?.name ?? "Drop a deck file here"}
              </p>
              <p className={s.dropTypes}>{FILE_TYPES}</p>
              <ActionButton
                className={s.chooseAction}
                onClick={() => chooser.current?.click()}
              >
                Choose file
              </ActionButton>
              <input
                ref={chooser}
                className={s.hiddenInput}
                type="file"
                accept={DECK_FILE_TYPES.join(",")}
                tabIndex={-1}
                aria-hidden="true"
                onChange={(event) => {
                  readFile(event.currentTarget.files?.[0]);
                  event.currentTarget.value = "";
                }}
              />
            </div>
          )}
          {fieldProblem && tab !== "link" && (
            <p id="import-deck-problem" className={s.message}>
              {fieldProblem}
            </p>
          )}
        </div>
        <div className={s.notice}>
          <FeedbackMessages
            label="Import messages"
            presentation="toast"
            items={notice.items}
          />
        </div>
      </div>
    </Dialog>
  );
}
