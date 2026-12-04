import { useRef, useState, type DragEvent, type ReactElement } from "react";
import {
  ActionButton,
  Dialog,
  FeedbackMessages,
  TextField,
  toast,
} from "@spellwake/ui";
import { useCommand, useNotice } from "../routes/account/operation";
import { succeeded } from "../decks/deck-sources";
import * as s from "../routes/import/import.css";

export type ImportSourceTab = "paste" | "link" | "file";

export type ImportListOutcome =
  | { status: "ok" }
  | { status: "fail"; message: string };

export type ImportLinkResolver = {
  /** Input placeholder shown on the Link tab. */
  placeholder: string;
  /** Hint text under the Link field. */
  hint: string;
  /** Accessible label for the URL input (visually hidden). */
  label: string;
  /** Validates a raw user-entered URL before calling `resolve`. */
  validate: (rawUrl: string) => boolean;
  /** Validation error shown when `validate` returns false. */
  invalidMessage: string;
  /** Normalizes a validated URL before passing to `resolve`. */
  normalize: (rawUrl: string) => string;
  /** Resolves the URL into plain text and an optional name. */
  resolve: (
    url: string,
  ) => Promise<
    | { status: "ok"; text: string; name?: string | undefined }
    | { status: "fail"; message: string }
  >;
};

export type ImportListDialogProps = {
  /** Dialog title and primary CTA label (e.g. "Import deck" or "Import cube"). */
  title: string;
  /** Accessible label for the tab strip (e.g. "Deck source" or "Cube source"). */
  sourceLabel: string;
  /** Accessible label for the paste textarea (e.g. "Deck list" or "Cube list"). */
  listLabel: string;
  /** Placeholder text inside the paste textarea. */
  pastePlaceholder: string;
  /** Validation message when submitting an empty paste box. */
  emptyPasteMessage: string;
  /** Dropzone prompt when no file is chosen yet. */
  dropPrompt: string;
  /** Allowed file extensions including leading dot (e.g. `[".txt", ".csv"]`). */
  fileExtensions: readonly string[];
  /** Maximum accepted file size in bytes. */
  maxFileBytes: number;
  /** Error shown when the chosen file fails extension, size, or parsing checks. */
  invalidFileMessage: string;
  /** Optional custom file parser (e.g. `.dek` / `.cod` extraction); defaults to raw UTF-8 text. */
  parseFile?: (
    filename: string,
    contents: string,
  ) => { status: "ok"; text: string } | { status: "fail" };
  /** Working status toast text while importing (e.g. "Importing deck…"). */
  workingText?: string;
  /** Optional Link tab configuration. When omitted, only Paste list and File tabs appear. */
  link?: ImportLinkResolver;
  /** Submits the imported text and optional derived name. */
  onImport: (
    text: string,
    suggestedName?: string,
  ) => Promise<ImportListOutcome>;
  onClose: () => void;
};

/**
 * Shared import modal for both Decks and Cubes: tabbed Paste list, optional
 * Link resolver, and File drag-and-drop using the canonical import.css shell.
 */
export function ImportListDialog({
  title,
  sourceLabel,
  listLabel,
  pastePlaceholder,
  emptyPasteMessage,
  dropPrompt,
  fileExtensions,
  maxFileBytes,
  invalidFileMessage,
  parseFile,
  workingText,
  link: linkConfig,
  onImport,
  onClose,
}: ImportListDialogProps): ReactElement {
  const tabs: readonly { value: ImportSourceTab; label: string }[] = linkConfig
    ? [
        { value: "paste", label: "Paste list" },
        { value: "link", label: "Link" },
        { value: "file", label: "File" },
      ]
    : [
        { value: "paste", label: "Paste list" },
        { value: "file", label: "File" },
      ];

  const [tab, setTab] = useState<ImportSourceTab>("paste");
  const [pasted, setPasted] = useState("");
  const [linkUrl, setLinkUrl] = useState("");
  const [file, setFile] = useState<{ name: string; text: string } | null>(null);
  const [problem, setProblem] = useState<{
    tab: ImportSourceTab;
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
    if (!fileExtensions.includes(extension) || chosen.size > maxFileBytes) {
      setFile(null);
      setProblem({ tab: "file", text: invalidFileMessage });
      return;
    }
    void chosen
      .text()
      .then((contents) => {
        if (parseFile) {
          const parsed = parseFile(chosen.name, contents);
          if (parsed.status === "ok") {
            setFile({ name: chosen.name, text: parsed.text });
          } else {
            setFile(null);
            setProblem({ tab: "file", text: invalidFileMessage });
          }
          return;
        }
        if (!contents.trim()) {
          setFile(null);
          setProblem({ tab: "file", text: "That file is empty." });
          return;
        }
        setFile({ name: chosen.name, text: contents });
      })
      .catch(() => {
        if (workingText) say("Couldn’t read that file.");
        else toast.error("Couldn’t read that file.");
      });
  };

  const submit = (): void => {
    if (isBusy) return;
    setProblem(null);
    notice.clear();

    if (tab === "link" && linkConfig) {
      if (!linkConfig.validate(linkUrl)) {
        setProblem({ tab, text: linkConfig.invalidMessage });
        return;
      }
      const targetUrl = linkConfig.normalize(linkUrl);
      if (workingText) say(workingText, "working");
      void command
        .run(async () => {
          const resolved = await linkConfig.resolve(targetUrl);
          if (resolved.status === "fail") return resolved;
          const imported = await onImport(resolved.text, resolved.name);
          return imported.status === "fail" ? imported : succeeded(undefined);
        })
        .then((outcome) => {
          if (outcome?.status === "fail") {
            if (workingText) say(outcome.message);
            else toast.error(outcome.message);
          } else {
            notice.clear();
          }
        });
      return;
    }

    let text: string;
    let suggestedName: string | undefined;
    if (tab === "paste") {
      if (pasted.trim() === "") {
        setProblem({ tab, text: emptyPasteMessage });
        return;
      }
      text = pasted;
    } else {
      if (!file) {
        setProblem({ tab, text: invalidFileMessage });
        return;
      }
      text = file.text;
      const base = file.name.replace(/\.[^.]+$/, "").trim();
      suggestedName = base || undefined;
    }

    if (workingText) say(workingText, "working");
    void command
      .run(async () => {
        const imported = await onImport(text, suggestedName);
        return imported.status === "fail" ? imported : succeeded(undefined);
      })
      .then((outcome) => {
        if (outcome?.status === "fail") {
          if (workingText) say(outcome.message);
          else toast.error(outcome.message);
        } else {
          notice.clear();
        }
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
      title={title}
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
            pending={isBusy}
            disabled={isBusy}
            onClick={submit}
          >
            {title}
          </ActionButton>
        </>
      }
    >
      <div className={s.body} data-import-source={tab}>
        <div className={s.tabBar} role="tablist" aria-label={sourceLabel}>
          {tabs.map(({ value, label }) => {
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
              id="import-list-textarea"
              aria-label={listLabel}
              className={s.list}
              value={pasted}
              placeholder={pastePlaceholder}
              spellCheck={false}
              aria-invalid={fieldProblem ? true : undefined}
              aria-describedby={
                fieldProblem ? "import-list-problem" : undefined
              }
              data-autofocus=""
              onChange={(event) => {
                setPasted(event.currentTarget.value);
                setProblem(null);
              }}
            />
          )}
          {tab === "link" && linkConfig && (
            <form
              className={s.linkForm}
              noValidate
              onSubmit={(event) => {
                event.preventDefault();
                submit();
              }}
            >
              <TextField
                label={linkConfig.label}
                hideLabel
                type="url"
                inputMode="url"
                autoComplete="off"
                spellCheck={false}
                placeholder={linkConfig.placeholder}
                value={linkUrl}
                onValueChange={(nextValue) => {
                  setLinkUrl(nextValue);
                  setProblem(null);
                }}
                {...(fieldProblem
                  ? { error: fieldProblem }
                  : { hint: linkConfig.hint })}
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
              <p className={s.dropTitle}>{file?.name ?? dropPrompt}</p>
              <p className={s.dropTypes}>{fileExtensions.join(", ")}</p>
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
                accept={fileExtensions.join(",")}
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
            <p id="import-list-problem" className={s.message}>
              {fieldProblem}
            </p>
          )}
        </div>
        {workingText && (
          <div className={s.notice}>
            <FeedbackMessages
              label="Import messages"
              presentation="toast"
              items={notice.items}
            />
          </div>
        )}
      </div>
    </Dialog>
  );
}
