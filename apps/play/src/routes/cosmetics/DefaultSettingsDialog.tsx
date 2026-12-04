import {
  useEffect,
  useId,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import {
  ActionButton,
  FeedbackMessages,
  LoadingShape,
  LoadingState,
  SplitStageDialog,
} from "@spellwake/ui";
import {
  KIND_NOUN,
  sameSelection,
  type AppearanceOptions,
  type CosmeticKind,
  type DefaultSelection,
  type DefaultSettingsSource,
} from "../../cosmetics/cosmetic-sources";
import type { Outcome } from "../../decks/deck-sources";
import { useCommand, useNotice } from "../account/operation";
import {
  CategoryStrip,
  ItemPreview,
  TileGrid,
  WearSeedControls,
  type Tile,
} from "./CosmeticPicker";
import * as s from "./cosmetics.css";

/**
 * Choosing an appearance: sleeves, card backs, dice, playmat, effects, and pet.
 * Built on the shared Two-Tone Split Stage dialog primitive:
 * - Left chamber (#10131a): bounded 3D/visual showcase with optional ambient artwork backdrop.
 * - Right pane (#191d27): header, horizontal category strip, gallery grid, and primary action.
 */
export function AppearanceDialog({
  title,
  subtitle,
  confirmLabel,
  working,
  options,
  initial,
  failure,
  onConfirm,
  onClose,
  returnFocusRef,
}: {
  title: string;
  subtitle: string;
  confirmLabel: string;
  /** The passive line shown while `onConfirm` runs, or null where it is instant. */
  working: string | null;
  /** Null while what the account owns is not yet known. */
  options: AppearanceOptions | null;
  /** The choices the dialog opens with. Null while they are not yet known. */
  initial: DefaultSelection | null;
  /** A read failure to say once, such as cosmetics that could not be loaded. */
  failure: string | null;
  /** Resolves to failure with a message to show; on success the dialog closes. */
  onConfirm: (selection: DefaultSelection) => Promise<Outcome>;
  onClose: () => void;
  returnFocusRef?: RefObject<HTMLElement | null>;
}): ReactElement {
  const panelId = useId();
  const [edited, setDraft] = useState<DefaultSelection | null>(null);
  const draft = edited ?? initial;
  const [kind, setKind] = useState<CosmeticKind>(
    options?.categories[0] ?? "sleeve",
  );
  const command = useCommand();
  const notice = useNotice();
  const { say } = notice;
  useEffect(() => {
    if (failure) say(failure);
  }, [failure, say]);

  useEffect(() => {
    if (options && !options.categories.includes(kind)) {
      setKind(options.categories[0] ?? "sleeve");
    }
  }, [options, kind]);

  const owned = options
    ? options.items.items.filter((item) => item.kind === kind)
    : [];
  const selectedId = draft ? draft[kind] : null;
  const selected = owned.find((item) => item.id === selectedId) ?? null;
  const tiles: Tile[] = options
    ? [
        ...(options.optional.includes(kind) ? [{ item: null }] : []),
        ...owned.map((item) => ({ item })),
      ]
    : [];
  const backdropArtUrl =
    selected?.look && "imageUrl" in selected.look
      ? selected.look.imageUrl
      : null;

  const isChanged =
    options !== null &&
    initial !== null &&
    draft !== null &&
    !sameSelection(draft, initial, options.categories);
  const confirm = (): void => {
    if (!draft || !isChanged) return;
    if (working) say(working, "working");
    void command
      .run(() => onConfirm(draft))
      .then((outcome) => {
        if (outcome?.status === "success") onClose();
        else if (outcome) say(outcome.message);
      });
  };

  const showcase =
    options && draft ? (
      <div className={s.splitShowcase}>
        <div className={s.splitPreviewFrame}>
          <ItemPreview item={selected} kind={kind} showBackdrop={false} />
        </div>
        <div className={s.splitCaption}>
          <p className={s.splitItemName}>{selected?.name ?? "None"}</p>
          {selected?.subtitle && (
            <p className={s.splitItemSub}>{selected.subtitle}</p>
          )}
          <WearSeedControls item={selected} />
        </div>
      </div>
    ) : (
      <div className={s.splitShowcase}>
        <LoadingState label="Loading preview">
          <LoadingShape width="220px" height="300px" />
        </LoadingState>
      </div>
    );

  return (
    <SplitStageDialog
      open
      title={title}
      showCloseButton
      className={s.splitShell}
      busy={command.isBusy}
      onClose={onClose}
      backdropArtUrl={backdropArtUrl}
      {...(selected?.badge
        ? { showcaseBadge: <span className={s.splitBadge}>{selected.badge}</span> }
        : {})}
      showcase={showcase}
      {...(returnFocusRef ? { returnFocusRef } : {})}
    >
      <div className={s.splitPane} data-cosmetic-picker="appearance">
        <div className={s.splitHeader}>
          <h2 className={s.splitHeading}>{title}</h2>
          {subtitle && <p className={s.splitSubheading}>{subtitle}</p>}
        </div>

        {options && draft ? (
          <>
            <CategoryStrip
              categories={options.categories}
              current={kind}
              onChange={setKind}
              panelId={panelId}
            />
            <div
              id={panelId}
              role="tabpanel"
              aria-label={KIND_NOUN[kind]}
              className={s.splitGallery}
            >
              <TileGrid
                kind={kind}
                tiles={tiles}
                selectedId={selectedId}
                showTick
                state={options.items.state}
                emptyText="No cosmetics found."
                onSelect={(itemId) => setDraft({ ...draft, [kind]: itemId })}
              />
            </div>
          </>
        ) : (
          <div className={s.splitGallery}>
            <LoadingState label="Loading your cosmetics">
              <LoadingShape width="100%" height="280px" />
            </LoadingState>
          </div>
        )}

        <div className={s.splitFooter}>
          <ActionButton
            className={s.action}
            emphasis="primary"
            disabled={!isChanged}
            pending={command.isBusy}
            onClick={confirm}
          >
            {confirmLabel}
          </ActionButton>
        </div>

        <div className={s.notice}>
          <FeedbackMessages
            label={`${title} messages`}
            presentation="toast"
            items={notice.items}
          />
        </div>
      </div>
    </SplitStageDialog>
  );
}

/**
 * Default settings: the appearance every new deck starts with. Save writes it
 * and closes.
 */
export function DefaultSettingsDialog({
  source,
  onClose,
  returnFocusRef,
}: {
  source: DefaultSettingsSource;
  onClose: () => void;
  returnFocusRef?: RefObject<HTMLElement | null>;
}): ReactElement {
  const ready = source.status === "ready" ? source : null;
  const isUnreadable =
    ready?.options.state === "failed" ||
    (source.status !== "ready" && source.status !== "loading");
  return (
    <AppearanceDialog
      title="Default settings"
      subtitle="Automatically applies to all new decks."
      confirmLabel="Save"
      working="Saving defaults…"
      options={
        ready
          ? {
              categories: ready.categories,
              optional: ready.optional,
              items: ready.options,
            }
          : null
      }
      initial={ready?.saved ?? null}
      failure={isUnreadable ? "Couldn’t load your cosmetics." : null}
      onConfirm={(selection) =>
        ready ? ready.save(selection) : Promise.reject(new Error("Not ready"))
      }
      onClose={onClose}
      {...(returnFocusRef ? { returnFocusRef } : {})}
    />
  );
}
