import {
  useEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactElement,
  type ReactNode,
} from "react";
import { useBlocker, useLocation, useNavigate } from "react-router-dom";
import {
  Copy,
  MoreVertical,
  Palette,
  Trash2,
  Upload,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  ConfirmationDialog,
  Tooltip,
} from "@spellwake/ui";

type BuilderMenuCommand = ComponentProps<typeof ActionMenu>["commands"][number];
import type {
  AppearanceOptions,
  DefaultSelection,
} from "../../cosmetics/cosmetic-sources";
import { AppearanceDialog } from "../../routes/cosmetics/CosmeticsDialog";
import { succeeded } from "../../decks/deck-sources";
import { TaskHeader } from "../shell/TaskHeader";
import { UnsavedChangesDialog } from "../UnsavedChangesDialog";
import {
  useDeviceClass,
  useOrientation,
  useShellLayout,
} from "../../lib/display-scale";
import { BuilderExportDialog } from "./BuilderExportDialog";
import {
  createUnsavedBlockerController,
  type UnsavedBlockerController,
} from "./unsaved-blocker";
import * as s from "../../routes/builder/builder.css";

export type BuilderPane = "deck" | "search" | "inspector";

export const EMPTY_BUILDER_APPEARANCE: DefaultSelection = {
  sleeve: null,
  back: null,
  dice: null,
  playmat: null,
  card_effect: null,
  sleeve_effect: null,
  playmat_effect: null,
  pet: null,
};

export type BuilderShellProps = {
  /** Entity kind for labels, copy, and dialogs. */
  kind: "deck" | "cube";
  /** True when editing an unsaved `/new` draft (hides Duplicate & Delete). */
  isNew: boolean;
  /** Back link label ("Decks" | "Cubes"). Omit for locked-in event flows. */
  backLabel?: string | undefined;
  /** Embedded builders close back to the parent without leaving its route. */
  onBack?: () => void;
  /** Fallback route when leaving directly without browser history. */
  shelfPath: string;
  /** Current title (editable when `onRename` is provided). */
  name: string;
  onRename?: ((next: string) => void) | undefined;
  /** True when draft differs from last saved snapshot. */
  isDirty: boolean;
  /** True when the deck or cube has zero cards (auto-removes on Back when `allowEmptyExit` is true). */
  isEmpty: boolean;
  isSaving: boolean;
  /** Label for the primary header CTA (defaults to `"Save"`). */
  saveLabel?: string;
  /** Override whether the primary header CTA is enabled (defaults to `isDirty && !isSaving`). */
  canSave?: boolean;
  /** Hide the Appearance button when the surface does not support cosmetic customization. */
  hideAppearance?: boolean;
  /** Custom labels for the narrow-viewport pane switcher. */
  paneLabels?: {
    deck?: string;
    search?: string;
    inspector?: string;
  };
  onSave: () => Promise<boolean>;
  /** Called to remove a saved empty item on Back or when Delete is confirmed. */
  onRemove?: (() => Promise<{ ok: true } | { ok: false; message: string }>) | null;
  /** Called when Duplicate is clicked in the overflow menu. */
  onDuplicate?: (() => Promise<void>) | null;
  /** Header status pills (issues, Canlander points, Commander bracket). */
  headerPills?: ReactNode;
  /** Domain-specific controls inside the wide-only header cluster (Format selector, Draft rules). */
  wideHeaderControls?: ReactNode;
  /** The main domain control on compact screens, in a row under the header or inside it on a phone's side. */
  compactHeader?: ReactNode;
  /** Extra compact-only commands to mirror wideHeaderControls inside the overflow menu. */
  compactMenuCommands?: readonly BuilderMenuCommand[];
  onCompactMenuCommand?: (id: string) => void;
  /** Current appearance selection and available cosmetic options. */
  appearance: DefaultSelection | null;
  appearanceOptions: AppearanceOptions | null;
  onAppearanceChange?: (next: DefaultSelection) => void;
  /** Optional showcase/face card front art URL for the Appearance preview. */
  showcaseCardFaceUrl?: string | null;
  /** Plain-text list for the shared Export dialog. Omit to hide Export. */
  getExportText?: () => string;
  /** Current active mobile pane. */
  pane: BuilderPane;
  onPaneChange: (next: BuilderPane) => void;
  /** Three builder panes rendered inside `.panes`. */
  children: ReactNode;
  /** Domain-specific extra dialogs (e.g. Cube Draft rules modal). */
  extraDialogs?: ReactNode;
  /** Optional external dialog open flag so callers can know if any modal is open. */
  onModalOpenChange?: (isOpen: boolean) => void;
};

/**
 * Shared 3-pane workbench shell for Deck Builder and Cube Builder:
 * TaskHeader, Appearance button + dialog, Save, overflow ActionMenu (hiding
 * Duplicate/Delete on new drafts), unsaved-changes blocker with safe delete/empty
 * exit guard, Export dialog, Delete confirmation, and narrow-viewport pane switcher.
 */
export function BuilderShell({
  kind,
  isNew,
  backLabel,
  onBack,
  shelfPath,
  name,
  onRename,
  isDirty,
  isEmpty,
  isSaving,
  saveLabel = "Save",
  canSave,
  hideAppearance = false,
  paneLabels,
  onSave,
  onRemove,
  onDuplicate,
  headerPills,
  wideHeaderControls,
  compactHeader,
  compactMenuCommands,
  onCompactMenuCommand,
  appearance,
  appearanceOptions,
  onAppearanceChange,
  showcaseCardFaceUrl,
  getExportText,
  pane,
  onPaneChange,
  children,
  extraDialogs,
  onModalOpenChange,
}: BuilderShellProps): ReactElement {
  const navigate = useNavigate();
  const location = useLocation();
  const isCompact = useShellLayout() === "compact";
  // A phone on its side has room in the header and none to spare below it.
  const isPhoneLandscape =
    useOrientation() === "landscape" && useDeviceClass() === "phone";
  const hasCompactRow =
    isCompact && Boolean(compactHeader) && !isPhoneLandscape;
  const isLeaving = useRef(false);

  const [dialog, setDialog] = useState<
    "export" | "delete" | "appearance" | null
  >(null);
  const [isDeleting, setIsDeleting] = useState(false);
  const [isSavingToLeave, setIsSavingToLeave] = useState(false);
  const blockerControllerRef = useRef<UnsavedBlockerController | null>(null);
  if (blockerControllerRef.current === null) {
    blockerControllerRef.current = createUnsavedBlockerController();
  }
  const blockerController = blockerControllerRef.current;

  useEffect(() => {
    onModalOpenChange?.(dialog !== null);
  }, [dialog, onModalOpenChange]);

  useEffect(() => {
    blockerController.mount();
    return () => {
      blockerController.unmount();
    };
  }, [blockerController]);

  const blocker = useBlocker(
    ({ currentLocation, nextLocation, historyAction }) => {
      if (!isDirty || isLeaving.current || currentLocation.pathname === nextLocation.pathname) {
        blockerController.noteUnblockedNavigation();
        return false;
      }
      if (nextLocation.state?.bypassUnsavedGuard === true) {
        blockerController.noteUnblockedNavigation();
        return false;
      }
      // Creating a deck or cube replaces its draft route from inside the successful save.
      const savedDeckId = nextLocation.state?.savedDraftDeckId;
      const opensSavedDeck = kind === "deck" && isNew && historyAction === "REPLACE"
        && typeof savedDeckId === "string" && nextLocation.pathname === `/decks/${savedDeckId}`;
      const savedCubeId = nextLocation.state?.savedDraftCubeId;
      const opensSavedCube = kind === "cube" && isNew && historyAction === "REPLACE"
        && typeof savedCubeId === "string" && nextLocation.pathname === `/cubes/${savedCubeId}`;
      if (opensSavedDeck || opensSavedCube) {
        blockerController.noteUnblockedNavigation();
        return false;
      }
      return true;
    },
  );
  blockerController.sync(blocker);

  useEffect(() => {
    if (!isDirty) return;
    const warn = (event: BeforeUnloadEvent): void => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [isDirty]);

  const entityLabel = kind === "deck" ? "Deck" : "Cube";
  const paneLabel = kind === "deck" ? "Deck" : "Cube";

  const leave = (): void => {
    // Never keep an empty saved deck/cube around when navigating back to the shelf.
    if (isEmpty) {
      isLeaving.current = true;
      if (!isNew && onRemove) {
        void onRemove();
      }
      void navigate(shelfPath, { replace: true });
      return;
    }
    if (location.key === "default") void navigate(shelfPath);
    else void navigate(-1);
  };

  const canDuplicate = !isNew && Boolean(onDuplicate);
  const canDelete = !isNew && Boolean(onRemove);

  const menuCommands: BuilderMenuCommand[] = [
    ...(canDuplicate
      ? [{ id: "duplicate", label: "Duplicate", leading: <Copy /> }]
      : []),
    ...(isCompact && compactMenuCommands ? compactMenuCommands : []),
    ...(!hideAppearance && isCompact && appearanceOptions && onAppearanceChange
      ? [{ id: "appearance", label: "Appearance", leading: <Palette /> }]
      : []),
    ...(getExportText
      ? [
          {
            id: "export",
            label: "Export",
            leading: <Upload />,
            disabled: isEmpty,
          },
        ]
      : []),
    ...(canDelete
      ? [
          {
            id: "delete",
            label: "Delete",
            leading: <Trash2 />,
            danger: true,
            dividerBefore: true,
          },
        ]
      : []),
  ];

  const exportText = dialog === "export" && getExportText ? getExportText() : "";
  const [isKeyboardNav, setIsKeyboardNav] = useState(false);
  const lastPointerPosRef = useRef<{ x: number; y: number } | null>(null);

  return (
    <section
      className={s.page}
      aria-label={`${entityLabel} builder`}
      data-keyboard-nav={isKeyboardNav ? "true" : undefined}
      onKeyDownCapture={(event) => {
        if (
          event.key === "ArrowUp" ||
          event.key === "ArrowDown" ||
          event.key === "ArrowLeft" ||
          event.key === "ArrowRight"
        ) {
          setIsKeyboardNav(true);
        }
      }}
      onPointerMoveCapture={(event) => {
        if (event.pointerType !== "mouse") return;
        const prev = lastPointerPosRef.current;
        if (
          prev &&
          Math.abs(event.clientX - prev.x) < 3 &&
          Math.abs(event.clientY - prev.y) < 3
        ) {
          return;
        }
        lastPointerPosRef.current = { x: event.clientX, y: event.clientY };
        if (isKeyboardNav) setIsKeyboardNav(false);
      }}
    >
      <TaskHeader
        {...(backLabel
          ? { back: { label: backLabel, onActivate: onBack ?? leave } }
          : {})}
        title={name}
        {...(onRename ? { onRename } : {})}
      >
        {isCompact && isPhoneLandscape && compactHeader}
        {!hasCompactRow && headerPills}

        <span className={s.wideOnly}>
          {wideHeaderControls}
          {!hideAppearance &&
            (appearanceOptions && onAppearanceChange ? (
              <ActionButton
                treatment="compact-form"
                icon={<Palette />}
                onClick={() => setDialog("appearance")}
              >
                Appearance
              </ActionButton>
            ) : (
              <Tooltip
                text={`This ${kind}’s appearance can’t be changed here`}
                placement="bottom"
                aria-disabled="true"
                className={s.pendingAction}
              >
                <Palette aria-hidden="true" /> Appearance
              </Tooltip>
            ))}
        </span>

        <ActionButton
          treatment="compact-form"
          emphasis="primary"
          pending={isSaving}
          pendingPlacement="center"
          disabled={
            canSave !== undefined ? !canSave || isSaving : !isDirty || isSaving
          }
          onClick={() => void onSave()}
        >
          {saveLabel}
        </ActionButton>

        {menuCommands.length > 0 && (
          <ActionMenu
            label={`${entityLabel} actions`}
            commands={menuCommands}
            onCommand={(command) => {
              if (command === "appearance") {
                setDialog("appearance");
                return;
              }
              if (command === "export" || command === "delete") {
                setDialog(command);
                return;
              }
              if (command === "duplicate") {
                void onDuplicate?.();
                return;
              }
              onCompactMenuCommand?.(command);
            }}
            trigger={
              <ActionButton
                treatment="compact-form"
                className={s.iconOnly}
                aria-label={`${entityLabel} actions`}
                icon={<MoreVertical />}
              />
            }
          />
        )}
      </TaskHeader>
      {hasCompactRow && pane === "deck" && (
        <div className={s.compactHeader}>
          {compactHeader}
          {headerPills}
        </div>
      )}

      <div className={s.workbench}>
        <div className={s.panes} data-pane={pane}>
          {children}
        </div>
      </div>

      <div
        className={s.paneSwitch}
        role="group"
        aria-label="Builder panes"
        data-frame="pane-switch"
      >
        {(
          [
            { id: "deck", label: paneLabels?.deck ?? paneLabel },
            { id: "search", label: paneLabels?.search ?? "Search" },
            { id: "inspector", label: paneLabels?.inspector ?? "Card" },
          ] as const
        ).map((choice) => (
          <button
            key={choice.id}
            type="button"
            className={s.paneChoice}
            aria-pressed={choice.id === pane}
            onClick={() => onPaneChange(choice.id)}
          >
            {choice.label}
          </button>
        ))}
      </div>

      <UnsavedChangesDialog
        open={blocker.state === "blocked"}
        itemName={name.trim() || "Untitled"}
        isSaving={isSaving || isSavingToLeave}
        onClose={() => {
          blockerController.reset();
        }}
        onDiscard={() => {
          blockerController.proceed();
        }}
        onSave={() => {
          const startedAsNew = isNew;
          void blockerController.saveAndProceed({
            onSave,
            onSavingChange: setIsSavingToLeave,
            ...(startedAsNew
              ? {
                  onAlreadyUnblocked: (target) => {
                    isLeaving.current = true;
                    void navigate(
                      {
                        pathname: target.pathname,
                        search: target.search,
                        hash: target.hash,
                      },
                      { state: target.state },
                    );
                  },
                }
              : {}),
          });
        }}
      />

      <BuilderExportDialog
        open={dialog === "export"}
        kind={kind}
        itemName={name}
        exportText={exportText}
        onClose={() => setDialog(null)}
      />

      {dialog === "appearance" && appearanceOptions && onAppearanceChange && (
        <AppearanceDialog
          initial={appearance ?? EMPTY_BUILDER_APPEARANCE}
          optional={appearanceOptions.optional}
          {...(showcaseCardFaceUrl !== undefined
            ? { showcaseCardFaceUrl }
            : {})}
          onConfirm={(next) => {
            onAppearanceChange(next);
            return Promise.resolve(succeeded(undefined));
          }}
          onClose={() => setDialog(null)}
        />
      )}

      <ConfirmationDialog
        open={dialog === "delete"}
        appearance="lobby"
        tone="danger"
        title={`Delete ${kind}?`}
        description={`Delete ${name}? This cannot be undone.`}
        cancelLabel="Cancel"
        confirmLabel="Delete"
        onCancel={() => {
          if (!isDeleting) setDialog(null);
        }}
        onConfirm={() => {
          if (!onRemove || isDeleting) return;
          setIsDeleting(true);
          void onRemove()
            .then((result) => {
              if (!result.ok) {
                setDialog(null);
                return;
              }
              isLeaving.current = true;
              void navigate(shelfPath, { replace: true });
            })
            .finally(() => setIsDeleting(false));
        }}
      />

      {extraDialogs}
    </section>
  );
}
