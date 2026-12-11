import {
  useEffect,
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
  Droplet,
  Eye,
  Monitor,
  Music,
  Sun,
  Users,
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
  ConfirmationDialog,
  Dialog,
  RadioGroup,
  RangeSlider,
  SelectMenu,
  SettingSwitch,
  toast,
} from "@spellwake/ui";
import {
  MessageConversation,
  type ConversationMessage,
} from "../messages/MessageThread";
import { TableSeatAvatar } from "../events/TableAvatar";
import { StageEmpty } from "../../components/StageEmpty";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import type { MatchChatEntry } from "../../match/match-sources";
import {
  CHAT_LIMIT,
  devSceneOptionsAtom,
  isDeveloperToolsEnabled,
  matchPreferences,
  readPreferences,
  settleDraft,
  type DevSceneOptions,
  type MatchPreferences,
} from "../../match/table-panels";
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
  messages,
  send,
  watching,
  draft,
  setDraft,
  onSeen,
  onClose,
}: {
  open: boolean;
  messages: readonly MatchChatEntry[];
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
  const reduced = useReducedMotion();
  const log = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  const [sending, setSending] = useState(false);
  const newest = messages.at(-1);

  useLayoutEffect(() => {
    const node = log.current;
    if (!open || !node) return;
    if (atEnd.current || newest?.isMine) {
      node.scrollTop = node.scrollHeight;
      atEnd.current = true;
    }
    if (atEnd.current && newest) onSeen(newest.id);
  }, [open, newest, onSeen]);
  useEffect(() => {
    if (open) atEnd.current = true;
  }, [open]);

  const submit = async (text: string) => {
    if (!send || sending) return;
    setSending(true);
    const accepted = await send(text).catch(() => false);
    setSending(false);
    if (!accepted) toast.error("Couldn’t send message.");
    setDraft((current) => settleDraft(current, text, accepted));
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.section
          className={s.chatPanel}
          aria-label="Table chat"
          data-table-chat={watching ? "watching" : "open"}
          initial={false}
          exit={reduced ? { opacity: 0 } : { opacity: 0, y: -6 }}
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
          <header className={s.panelHeader}>
            Table chat
            <button
              type="button"
              className={s.panelClose}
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
            onScroll={(event) => {
              const node = event.currentTarget;
              atEnd.current =
                node.scrollHeight - node.scrollTop - node.clientHeight < AT_END;
              if (atEnd.current && newest) onSeen(newest.id);
            }}
            messages={messages.map(
              (message): ConversationMessage => ({
                id: message.id,
                body: message.body,
                createdAt: message.sentAt,
                senderKey: message.senderId,
                senderName: message.isMine ? "You" : message.senderName,
                isMine: message.isMine,
              }),
            )}
            empty={
              <StageEmpty>
                <p className={s.chatQuiet}>No messages yet.</p>
              </StageEmpty>
            }
            renderAvatar={(msg) => (
              <TableSeatAvatar
                accountId={msg.senderKey || null}
                isBot={false}
                diameter={30}
              />
            )}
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
    </AnimatePresence>
  );
}

const CHANNELS = [
  { key: "master", name: "Master volume", Icon: Volume2 },
  { key: "music", name: "Music", Icon: Music },
  { key: "effects", name: "Sound effects", Icon: AudioLines },
] as const;

const SEAT_PREVIEW_OPTIONS = [
  { value: "auto", label: "Auto" },
  { value: "2", label: "2P" },
  { value: "4", label: "4P" },
  { value: "6", label: "6P" },
] as const;

/**
 * Match settings: audio, gameplay, 3D graphics quality & camera angle, plus
 * non-production developer options (Free-Look camera, perf HUD, lighting diagnostic).
 */
export function MatchSettings({
  open,
  onClose,
  onConcede,
  rooms = [],
}: {
  open: boolean;
  onClose: () => void;
  /** Absent for a player who is watching. */
  onConcede?: (() => void) | undefined;
  /** Available 3D room scenes from the configured room catalog. */
  rooms?: readonly RoomCatalogEntry[];
}): ReactElement {
  const [stored, store] = useAtom(matchPreferences);
  const [devOptions, setDevOptions] = useAtom(devSceneOptionsAtom);
  const preferences = readPreferences(stored);
  const change = (next: Partial<MatchPreferences>) =>
    store({ ...preferences, ...next });
  const changeDev = (next: Partial<DevSceneOptions>) =>
    setDevOptions((current) => ({ ...current, ...next }));

  const devEnabled = import.meta.env.DEV && isDeveloperToolsEnabled();
  const bakedRoomCount = rooms.filter((room) => room.manifestPath.length > 0).length;
  const roomSelectOptions = [
    {
      value: "auto",
      label: bakedRoomCount > 1 ? "Random table" : "Default Room",
    },
    ...rooms.map((room) => ({ value: room.id, label: room.name })),
  ];

  return (
    <Dialog open={open} title="Settings" size="compact" onClose={onClose}>
      <div className={s.settings}>
        {CHANNELS.map(({ key, name, Icon }) => (
          <div key={key} className={s.setting}>
            <span className={s.settingName}>
              <Icon aria-hidden="true" />
              {name}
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
        <div className={`${s.setting} ${s.settingRule}`}>
          <span className={s.settingName}>
            <Droplet aria-hidden="true" />
            Auto-tap mana
          </span>
          <SettingSwitch
            label="Auto-tap mana"
            checked={preferences.autoTap}
            onCheckedChange={(autoTap) => change({ autoTap })}
          />
        </div>
        <div className={s.setting}>
          <span className={s.settingName}>
            <Zap aria-hidden="true" />
            Fast animations (Spike Mode)
          </span>
          <SettingSwitch
            label="Fast animations"
            checked={preferences.spikeFastMode}
            onCheckedChange={(spikeFastMode) => change({ spikeFastMode })}
          />
        </div>

        <p className={s.settingSectionHeading}>Graphics</p>
        <div className={s.settingStack}>
          <span className={s.settingName}>
            <Monitor aria-hidden="true" />
            Quality
          </span>
          <RadioGroup
            label="Graphics quality"
            treatment="chips"
            value={preferences.graphicsQuality}
            options={GRAPHICS_QUALITY_OPTIONS}
            onValueChange={(value) =>
              change({ graphicsQuality: parseGraphicsQuality(value) })
            }
          />
        </div>
        <div className={s.settingStack}>
          <span className={s.settingName}>
            <Camera aria-hidden="true" />
            Camera angle
          </span>
          <RadioGroup
            label="Camera angle"
            treatment="chips"
            value={preferences.cameraAngle}
            options={CAMERA_ANGLE_OPTIONS}
            onValueChange={(value) =>
              change({ cameraAngle: parseCameraAngleMode(value) })
            }
          />
        </div>
        {rooms.length > 1 && (
          <div className={s.setting}>
            <span className={s.settingName}>Room</span>
            <span className={s.settingControl}>
              <SelectMenu
                label="3D room scene"
                value={preferences.roomId}
                options={roomSelectOptions}
                onValueChange={(roomId) => change({ roomId })}
              />
            </span>
          </div>
        )}

        {devEnabled && (
          <>
            <p className={s.settingSectionHeading}>
              <span>Developer</span>
              <span className={s.devOnlyBadge}>DEV ONLY</span>
            </p>
            <div className={s.setting}>
              <span className={s.settingName}>
                <Eye aria-hidden="true" />
                Free-Look camera
              </span>
              <SettingSwitch
                label="Free-Look camera"
                checked={devOptions.freeLook}
                onCheckedChange={(freeLook) => changeDev({ freeLook })}
              />
            </div>
            <div className={s.setting}>
              <span className={s.settingName}>
                <Activity aria-hidden="true" />
                Performance HUD
              </span>
              <SettingSwitch
                label="Performance HUD"
                checked={devOptions.showPerfHud}
                onCheckedChange={(showPerfHud) => changeDev({ showPerfHud })}
              />
            </div>
            <div className={s.setting}>
              <span className={s.settingName}>
                <Sun aria-hidden="true" />
                Cycles lightmaps
              </span>
              <SettingSwitch
                label="Cycles lightmaps"
                checked={devOptions.lightingMode === "baked"}
                onCheckedChange={(baked) =>
                  changeDev({ lightingMode: baked ? "baked" : "raw" })
                }
              />
            </div>
            <div className={s.settingStack}>
              <span className={s.settingName}>
                <Users aria-hidden="true" />
                Room chairs
              </span>
              <RadioGroup
                label="Preview room chair layout"
                treatment="chips"
                value={
                  devOptions.previewSeatCount === null
                    ? "auto"
                    : String(devOptions.previewSeatCount)
                }
                options={SEAT_PREVIEW_OPTIONS}
                onValueChange={(value) =>
                  changeDev({
                    previewSeatCount:
                      value === "2" || value === "4" || value === "6"
                        ? (Number(value) as 2 | 4 | 6)
                        : null,
                  })
                }
              />
            </div>
          </>
        )}

        {onConcede && (
          <button type="button" className={s.concedeEntry} onClick={onConcede}>
            Concede
          </button>
        )}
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
  onCancel,
  onConfirm,
}: {
  open: boolean;
  pending: boolean;
  failed: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}): ReactElement {
  useToastFeedback(
    open && failed
      ? [{ id: "concede-failed", tone: "error", text: "Couldn’t concede." }]
      : [],
  );
  return (
    <ConfirmationDialog
      open={open}
      appearance="match"
      tone="danger"
      title="Concede?"
      description="You can stay and watch."
      cancelLabel="Cancel"
      confirmLabel="Concede"
      pending={pending}
      dismissOnBackdrop
      onCancel={onCancel}
      onConfirm={onConfirm}
    />
  );
}
