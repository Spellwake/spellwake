import {
  lazy,
  Suspense,
  useLayoutEffect,
  useRef,
  useState,
  type Dispatch,
  type ReactElement,
  type SetStateAction,
} from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useAtom } from "jotai";
import {
  Activity,
  AudioLines,
  Camera,
  LogOut,
  Droplet,
  Pause,
  Eye,
  Globe,
  Monitor,
  Music,
  Volume2,
  X,
  Zap,
} from "@spellwake/ui/icons";
import {
  CAMERA_ANGLE_OPTIONS,
  GRAPHICS_QUALITY_OPTIONS,
  parseCameraAngleMode,
  parseGraphicsQuality,
  type RoomCatalogEntry,
} from "@spellwake/game-scene";
import {
  ActionButton,
  ActionMenu,
  Dialog,
  EmptyState,
  TabBar,
  RangeSlider,
  SelectMenu,
  isLongOptionList,
  SettingSwitch,
  toast,
} from "@spellwake/ui";
import { recentReportMessageIds } from "../../messaging/report-messages";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { concessionPrompt } from "../../match/game-result";
import { ReportPlayerDialog } from "../moderation/ReportPlayerDialog";
import {
  ChatAvatarTooltip,
  MessageConversation,
  type ConversationMessage,
} from "../messages/MessageThread";
import { useMessageReactions } from "../messages/use-message-reactions";
import { TableSeatAvatar } from "../events/TableAvatar";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import type {
  MatchChatEntry,
  MatchChatStatusEvent,
  ReadyMatch,
} from "../../match/match-sources";
import {
  buildTableChatTimeline,
  CHAT_LIMIT,
  useDeveloperScene,
  isDeveloperToolsEnabled,
  matchPreferences,
  parseAiChatAuthor,
  readPreferences,
  resolveTableChatSender,
  settleDraft,
  type DevSceneOptions,
  type MatchPreferences,
} from "../../match/table-panels";
import { MatchControlsPanel } from "./MatchControlsPanel";
import * as account from "../account/account-modal.css";
import * as inbox from "../messages/messages.css";
import * as end from "./game-end.css";
import * as s from "./match.css";

/** How close to the end of the history counts as reading the newest message. */
const AT_END = 24;

/**
 * This table's conversation, as approved (CM-02 to CM-05, CM-11): a floating
 * panel that never pauses the game. The draft belongs to the owner, so
 * closing the panel keeps it. A message is added only once it is accepted.
 */
export function TableChat({
  open,
  fastMode = false,
  matchId = null,
  humanOpponents = [],
  seatNames,
  messages,
  statusEvents = [],
  send,
  watching,
  draft,
  setDraft,
  onSeen,
  onClose,
}: {
  open: boolean;
  fastMode?: boolean;
  matchId?: string | null;
  humanOpponents?: ReadonlyArray<{ accountId: string; username: string }> | undefined;
  seatNames?: ReadonlyMap<string, string> | undefined;
  messages: readonly MatchChatEntry[];
  statusEvents?: readonly MatchChatStatusEvent[] | undefined;
  /** Null where this table cannot send. */
  send: ((body: string) => Promise<boolean>) | null;
  /** A player who conceded reads the chat and cannot write. */
  watching: boolean;
  draft: string;
  setDraft: Dispatch<SetStateAction<string>>;
  /** The newest message is on screen. */
  onSeen: (id: string) => void;
  onClose: () => void;
}): ReactElement {
  const reduced = useReducedMotion() || fastMode;
  const log = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  const [sending, setSending] = useState(false);
  const [reportTarget, setReportTarget] = useState<{
    accountId: string;
    username: string;
    surface: "table_chat" | "game_seat";
  } | null>(null);
  const newest = messages.at(-1);
  const reactionsController = useMessageReactions("conversation", {
    contextKey: matchId ?? null,
  });
  const serverReactionsById = new Map(
    messages.map((m) => [m.id, m.reactions]),
  );

  const senderMetaById = new Map<
    string,
    { aiTier: "normal" | "advanced" | null; tooltipLabel: string }
  >();
  for (const m of messages) {
    if (!m.senderId) continue;
    const resolved = resolveTableChatSender(m.senderId, m.senderName, seatNames);
    senderMetaById.set(m.senderId, {
      aiTier: resolved.aiTier,
      tooltipLabel: resolved.tooltipLabel,
    });
  }

  const chatSenderIds = new Set(
    messages
      .filter((m) => !m.isMine && Boolean(m.senderId) && !parseAiChatAuthor(m.senderName))
      .map((m) => m.senderId),
  );
  const reportableSenders = Array.from(
    (() => {
      const acc = new Map<string, string>();
      for (const m of messages) {
        if (!m.isMine && m.senderId && !parseAiChatAuthor(m.senderName) && !acc.has(m.senderId)) {
          acc.set(m.senderId, m.senderName || "Player");
        }
      }
      for (const opp of humanOpponents) {
        if (opp.accountId && !acc.has(opp.accountId)) {
          acc.set(opp.accountId, opp.username || "Player");
        }
      }
      return acc;
    })().entries(),
  );

  useLayoutEffect(() => {
    const node = log.current;
    if (!open || !node) {
      atEnd.current = true;
      return;
    }
    if (atEnd.current || newest?.isMine) {
      node.scrollTop = node.scrollHeight;
      atEnd.current = true;
    }
    if (atEnd.current && newest) onSeen(newest.id);
  }, [open, newest, onSeen]);

  const submit = async (text: string) => {
    if (!send || sending) return;
    setSending(true);
    const accepted = await send(text).catch(() => false);
    setSending(false);
    if (!accepted) toast.error("Message unconfirmed. Check chat before sending again.");
    setDraft((current) => settleDraft(current, text, accepted));
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.section
          className={`${inbox.panel} ${s.chatPanel}`}
          aria-label="Table chat"
          data-table-chat={watching ? "watching" : "open"}
          initial={reduced ? false : { opacity: 0, y: 12 }}
          animate={{ opacity: 1, y: 0 }}
          exit={reduced ? { opacity: 0 } : { opacity: 0, y: 6 }}
          transition={{
            duration: reduced ? 0 : 0.24,
            ease: [0.22, 1, 0.36, 1],
          }}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            event.stopPropagation();
            onClose();
          }}
        >
          <header className={inbox.head}>
            <div className={inbox.headText}>
              <h2 className={inbox.title}>Table chat</h2>
            </div>
            {reportableSenders.length > 0 && (
              <ActionMenu
                label="Report player"
                commands={reportableSenders.map(([accountId, username]) => ({
                  id: accountId,
                  label: `Report ${username}`,
                }))}
                onCommand={(id) => {
                  const found = reportableSenders.find(([aid]) => aid === id);
                  if (found) {
                    setReportTarget({
                      accountId: found[0],
                      username: found[1],
                      surface: chatSenderIds.has(found[0]) ? "table_chat" : "game_seat",
                    });
                  }
                }}
                trigger={
                  <button
                    type="button"
                    className={inbox.clearButton}
                    aria-label="Report player from table chat"
                  >
                    Report
                  </button>
                }
              />
            )}
            <button
              type="button"
              className={inbox.iconButton}
              aria-label="Close table chat"
              onClick={onClose}
            >
              <X aria-hidden="true" />
            </button>
          </header>
          <MessageConversation
            scrollRef={log}
            ariaLabel="Table messages"
            tabIndex={0}
            showSenderNames
            currentUsername={reactionsController.currentUsername}
            onToggleReaction={
              !watching && reactionsController.canReact
                ? (messageId, emoji) => {
                    void reactionsController.toggleReaction(
                      messageId,
                      emoji,
                      serverReactionsById.get(messageId),
                    );
                  }
                : undefined
            }
            onScroll={(event) => {
              const node = event.currentTarget;
              atEnd.current =
                node.scrollHeight - node.scrollTop - node.clientHeight < AT_END;
              if (atEnd.current && newest) onSeen(newest.id);
            }}
            messages={buildTableChatTimeline(
              messages,
              statusEvents,
              seatNames,
            ).map((entry): ConversationMessage => ({
              id: entry.id,
              kind: entry.kind,
              body: entry.body,
              createdAt: entry.createdAt,
              senderKey: entry.senderKey,
              ...(entry.senderName ? { senderName: entry.senderName } : {}),
              isMine: entry.isMine,
              ...(entry.kind === "message"
                ? {
                    reactions: reactionsController.resolveReactions(
                      entry.id,
                      entry.reactions,
                    ),
                  }
                : {}),
            }))}
            empty={
              <div className={inbox.empty}>
                <EmptyState
                  title={
                    watching || !send
                      ? "No messages yet"
                      : "Start a conversation"
                  }
                  illustration="conversation"
                />
              </div>
            }
            renderAvatar={(msg) => {
              const meta = msg.senderKey
                ? senderMetaById.get(msg.senderKey)
                : undefined;
              const botTier = meta?.aiTier ?? null;
              const label = meta?.tooltipLabel ?? msg.senderName ?? "Player";
              return (
                <ChatAvatarTooltip label={label}>
                  <TableSeatAvatar
                    accountId={botTier ? null : msg.senderKey || null}
                    isBot={botTier !== null}
                    aiTier={botTier}
                    diameter={30}
                  />
                </ChatAvatarTooltip>
              );
            }}
            composer={
              watching || !send
                ? null
                : {
                    label: "Message the table",
                    placeholder: "Message the table…",
                    value: draft,
                    maxLength: CHAT_LIMIT,
                    canSubmit: draft.trim().length > 0,
                    isSending: sending,
                    onChange: setDraft,
                    onSend: () => void submit(draft.trim()),
                  }
            }
            footer={
              watching || !send ? (
                <p className={s.chatQuiet}>Chat is read-only.</p>
              ) : undefined
            }
          />
        </motion.section>
      )}
      {reportTarget && (
        <ReportPlayerDialog
          open
          reportedAccountId={reportTarget.accountId}
          reportedUsername={reportTarget.username}
          sourceSurface={reportTarget.surface}
          matchId={matchId}
          recentMessageIds={recentReportMessageIds(
            messages,
            (ev) => !ev.isMine && ev.senderId === reportTarget.accountId,
          )}
          onClose={() => setReportTarget(null)}
        />
      )}
    </AnimatePresence>
  );
}

const CHANNELS = [
  { key: "master", name: "Master volume", Icon: Volume2 },
  { key: "music", name: "Music", Icon: Music },
  { key: "effects", name: "Sound effects", Icon: AudioLines },
] as const;

const DeveloperGameTools = import.meta.env.DEV
  ? lazy(() => import("./DeveloperGameTools"))
  : null;

/** Players control audio and gameplay. Scene overrides belong to developer tools. */
export function MatchSettings({
  open,
  onClose,
  onConcede,
  onLeave,
  fullControl,
  developerSource,
  rooms = [],
  roomChoice,
  onRoomChange,
}: {
  open: boolean;
  onClose: () => void;
  fullControl?: { enabled: boolean; shortcut: string; toggle: () => void } | undefined;
  /** Absent for a player who is watching. */
  onConcede?: (() => void) | undefined;
  /** Shown when the player is watching (e.g., conceded/eliminated in multiplayer) so they can exit. */
  onLeave?: (() => void) | undefined;
  /** Available 3D room scenes from the configured room catalog. */
  rooms?: readonly RoomCatalogEntry[];
  roomChoice?: string;
  onRoomChange?: ((id: string) => void) | undefined;
  developerSource?: ReadyMatch | undefined;
}): ReactElement {
  const [stored, store] = useAtom(matchPreferences);
  const [devOptions, setDevOptions] = useDeveloperScene();
  const preferences = readPreferences(stored);
  const change = (next: Partial<MatchPreferences>) =>
    store({ ...preferences, ...next });
  const changeDev = (next: Partial<DevSceneOptions>) =>
    setDevOptions((current) => ({ ...current, ...next }));

  const devEnabled = import.meta.env.DEV && isDeveloperToolsEnabled() && !!developerSource?.developerCards;
  const [selected, setSection] = useState("game");
  useLayoutEffect(() => {
    if (!devEnabled && selected === "developer") setSection("game");
  }, [devEnabled, selected]);
  const section = selected === "developer" && !devEnabled ? "game" : selected;
  const tabs = [
    { value: "game", label: "Game" },
    { value: "controls", label: "Controls" },
    ...(devEnabled ? [{ value: "developer", label: "Developer" }] : []),
  ];
  const roomSelectOptions = [
    {
      value: "auto",
      label: "Automatic",
    },
    ...rooms.map((room) => ({ value: room.id, label: room.name })),
  ];

  return (
    <Dialog
      open={open}
      title="Settings"
      size="standard"
      chrome="bare"
      className={`${account.modalShell} ${s.settingsShell}`}
      onClose={onClose}
    >
      <div className={`${account.rightPane} ${s.settings}`}>
        <header className={account.viewHeader}>
          <h2 className={account.viewTitle}>Settings</h2>
        </header>
        <TabBar
          label="Settings"
          tabs={tabs}
          value={section}
          onValueChange={setSection}
          layout="stretch"
        />
        {section === "game" && (
          <div className={s.settingGroup} role="tabpanel" aria-label="Game">
            {CHANNELS.map(({ key, name, Icon }) => (
              <div key={key} className={account.staticRow}>
                <span className={account.rowLeft}>
                  <span className={account.rowIcon}>
                    <Icon aria-hidden="true" size={20} strokeWidth={1.7} />
                  </span>
                  <span className={account.rowTitle}>{name}</span>
                </span>
                <span className={s.settingControl}>
                  <RangeSlider
                    label={name}
                    value={preferences[key]}
                    min={0}
                    max={100}
                    step={1}
                    valueText={`${preferences[key]}%`}
                    onValueChange={(value) => change({ [key]: value })}
                  />
                </span>
              </div>
            ))}
            <div className={account.staticRow}>
              <span className={account.rowLeft}>
                <span className={account.rowIcon}>
                  <Droplet aria-hidden="true" size={20} strokeWidth={1.7} />
                </span>
                <span className={account.rowTitle}>Auto-tap mana</span>
              </span>
              <SettingSwitch
                label="Auto-tap mana"
                checked={preferences.autoTap}
                onCheckedChange={(autoTap) => change({ autoTap })}
              />
            </div>
            {fullControl && (
              <div className={account.staticRow}>
                <span className={account.rowLeft}>
                  <span className={account.rowIcon}>
                    <Pause aria-hidden="true" size={20} strokeWidth={1.7} />
                  </span>
                  <span className={account.rowCopy}>
                    <span className={account.rowTitle}>Full control</span>
                    {fullControl.shortcut && (
                      <span className={account.rowStatus}>
                        {fullControl.shortcut}
                      </span>
                    )}
                  </span>
                </span>
                <SettingSwitch
                  label="Full control"
                  checked={fullControl.enabled}
                  onCheckedChange={fullControl.toggle}
                />
              </div>
            )}
            <div className={account.staticRow}>
              <span className={account.rowLeft}>
                <span className={account.rowIcon}>
                  <Zap aria-hidden="true" size={20} strokeWidth={1.7} />
                </span>
                <span className={account.rowTitle}>Fast animations</span>
              </span>
              <SettingSwitch
                label="Fast animations"
                checked={preferences.spikeFastMode}
                onCheckedChange={(spikeFastMode) => change({ spikeFastMode })}
              />
            </div>
          </div>
        )}
        {section === "controls" && (
          <MatchControlsPanel active={open && section === "controls"} />
        )}
        {devEnabled && section === "developer" && (
          <div
            className={s.settingGroup}
            role="tabpanel"
            aria-label="Developer"
          >
            <div className={account.staticRow}>
              <span className={account.rowLeft}>
                <span className={account.rowIcon}>
                  <Monitor aria-hidden="true" size={20} strokeWidth={1.7} />
                </span>
                <span className={account.rowTitle}>Quality</span>
              </span>
              <span className={s.settingControl}>
                <SelectMenu
                  label="Graphics quality"
                  value={devOptions.graphicsQuality}
                  options={GRAPHICS_QUALITY_OPTIONS.map((option) =>
                    option.value === "potato"
                      ? { ...option, label: "Low power" }
                      : option,
                  )}
                  onValueChange={(value) =>
                    changeDev({ graphicsQuality: parseGraphicsQuality(value) })
                  }
                />
              </span>
            </div>
            <div className={account.staticRow}>
              <span className={account.rowLeft}>
                <span className={account.rowIcon}>
                  <Camera aria-hidden="true" size={20} strokeWidth={1.7} />
                </span>
                <span className={account.rowTitle}>Camera angle</span>
              </span>
              <span className={s.settingControl}>
                <SelectMenu
                  label="Camera angle"
                  value={devOptions.cameraAngle}
                  options={CAMERA_ANGLE_OPTIONS}
                  onValueChange={(value) =>
                    changeDev({ cameraAngle: parseCameraAngleMode(value) })
                  }
                />
              </span>
            </div>
            {onRoomChange && roomChoice && rooms.length > 1 && (
              <div className={account.staticRow}>
                <span className={account.rowLeft}>
                  <span className={account.rowIcon}>
                    <Globe aria-hidden="true" size={20} strokeWidth={1.7} />
                  </span>
                  <span className={account.rowTitle}>Match room</span>
                </span>
                <span className={s.settingControl}>
                  <SelectMenu
                    label="Match room"
                    searchable={isLongOptionList(rooms.length)}
                    value={roomChoice}
                    options={roomSelectOptions}
                    onValueChange={onRoomChange}
                  />
                </span>
              </div>
            )}
            <div className={account.staticRow}>
              <span className={account.rowLeft}>
                <span className={account.rowIcon}>
                  <Eye aria-hidden="true" size={20} strokeWidth={1.7} />
                </span>
                <span className={account.rowTitle}>Free-Look camera</span>
              </span>
              <SettingSwitch
                label="Free-Look camera"
                checked={devOptions.freeLook}
                onCheckedChange={(freeLook) => changeDev({ freeLook })}
              />
            </div>
            <div className={account.staticRow}>
              <span className={account.rowLeft}>
                <span className={account.rowIcon}>
                  <Activity aria-hidden="true" size={20} strokeWidth={1.7} />
                </span>
                <span className={account.rowTitle}>Performance HUD</span>
              </span>
              <SettingSwitch
                label="Performance HUD"
                checked={devOptions.showPerfHud}
                onCheckedChange={(showPerfHud) => changeDev({ showPerfHud })}
              />
            </div>
            {open && DeveloperGameTools && developerSource?.developerCards && (
              <Suspense fallback={null}>
                <DeveloperGameTools
                  key={developerSource.developerScope}
                  source={developerSource}
                />
              </Suspense>
            )}
          </div>
        )}

        {onConcede ? (
          <button
            type="button"
            className={`${account.interactiveRow} ${account.dangerRow}`}
            onClick={onConcede}
          >
            <span className={account.rowLeft}>
              <span
                className={`${account.rowIcon} ${account.dangerIcon}`}
                aria-hidden="true"
              >
                <LogOut size={20} strokeWidth={1.7} />
              </span>
              <span className={`${account.rowTitle} ${account.dangerRowTitle}`}>
                Concede
              </span>
            </span>
          </button>
        ) : onLeave ? (
          <button
            type="button"
            className={account.interactiveRow}
            onClick={onLeave}
          >
            <span className={account.rowLeft}>
              <span className={account.rowIcon} aria-hidden="true">
                <LogOut size={20} strokeWidth={1.7} />
              </span>
              <span className={account.rowTitle}>Leave match</span>
            </span>
          </button>
        ) : null}
      </div>
    </Dialog>
  );
}

/**
 * Conceding, as approved (CM-08, CM-10B, CM-10C): one confirmation, guarded
 * while the game answers, which keeps its place with a short line if the game
 * refuses.
 */
export function ConcedeConfirmation({
  open,
  pending,
  failed,
  snapshot,
  title: titleOverride,
  description: descriptionOverride,
  confirmLabel = "Concede",
  cancelLabel = "Stay at table",
  confirmDisabled = false,
  onCancel,
  onConfirm,
}: {
  open: boolean;
  pending: boolean;
  failed: boolean;
  snapshot: PlayerSnapshot;
  title?: string | undefined;
  description?: string | undefined;
  confirmLabel?: string | undefined;
  cancelLabel?: string | undefined;
  confirmDisabled?: boolean | undefined;
  onCancel: () => void;
  onConfirm: () => void;
}): ReactElement | null {
  const dialogRef = useRef<HTMLDialogElement>(null);
  useToastFeedback(
    open && failed
      ? [{ id: "concede-failed", tone: "error", text: "Couldn’t concede." }]
      : [],
  );
  useLayoutEffect(() => {
    const node = dialogRef.current;
    if (!open || !node) return;
    if (!node.open) node.showModal();
    return () => {
      if (node.open) node.close();
    };
  }, [open]);

  if (!open) return null;
  const prompt = concessionPrompt(snapshot);
  const title = titleOverride ?? prompt.title;
  const description = descriptionOverride ?? prompt.description;

  return (
    <dialog
      ref={dialogRef}
      className={end.concedeBackdrop}
      aria-label={title}
      onCancel={(event) => {
        event.preventDefault();
        if (!pending) onCancel();
      }}
      onClick={(event) => {
        if (!pending && event.target === dialogRef.current) onCancel();
      }}
    >
      <section className={end.concedeCard}>
        <div className={end.concedeCrest} aria-hidden="true">
          <span className={end.concedeMedallion}>
            <LogOut size={20} strokeWidth={1.75} />
          </span>
        </div>
        <h2 className={end.concedeTitle}>{title}</h2>
        <p className={end.concedeBody}>{description}</p>
        <div className={end.concedeActions}>
          <ActionButton disabled={pending} onClick={onCancel}>
            {cancelLabel}
          </ActionButton>
          <ActionButton
            className={end.concedeDangerBtn}
            disabled={confirmDisabled}
            pending={pending}
            pendingPlacement="center"
            onClick={onConfirm}
          >
            {confirmLabel}
          </ActionButton>
        </div>
      </section>
    </dialog>
  );
}
