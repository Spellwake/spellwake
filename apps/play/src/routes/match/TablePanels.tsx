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
  ChatComposer,
  ChatMessage,
  ConfirmationDialog,
  Dialog,
  RadioGroup,
  RangeSlider,
  SelectMenu,
  SettingSwitch,
} from "@spellwake/ui";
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
  const [refused, setRefused] = useState(false);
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
    setRefused(false);
    const accepted = await send(text).catch(() => false);
    setSending(false);
    setRefused(!accepted);
    setDraft((current) => settleDraft(current, text, accepted));
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.section
          className={s.chatPanel}
          aria-label="Table chat"
          data-table-chat={watching ? "watching" : "open"}
          initial={reduced ? false : { opacity: 0, y: -8 }}
          animate={{ opacity: 1, y: 0 }}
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
          <div
            ref={log}
            className={s.chatLog}
            role="log"
            aria-label="Table messages"
            tabIndex={0}
            onScroll={(event) => {
              const node = event.currentTarget;
              atEnd.current =
                node.scrollHeight - node.scrollTop - node.clientHeight < AT_END;
              if (atEnd.current && newest) onSeen(newest.id);
            }}
          >
            {messages.length === 0 ? (
              <p className={s.chatQuiet}>No messages yet.</p>
            ) : (
              messages.map((message) => (
                <ChatMessage
                  key={message.id}
                  surface="table"
                  author={message.isMine ? "You" : message.senderName}
                  body={message.body}
                />
              ))
            )}
          </div>
          {refused && (
            <p className={s.chatRefused} role="status">
              Couldn’t send message.
            </p>
          )}
          {watching || !send ? (
            <ChatComposer mode="watching" />
          ) : (
            <ChatComposer
              mode="editable"
              surface="table"
              maxCharacters={CHAT_LIMIT}
              pending={sending}
              value={draft}
              placeholder="Message the table…"
              onChange={(text) => {
                setDraft(text);
                if (refused) setRefused(false);
              }}
              onSend={(text) => void submit(text)}
            />
          )}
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
  const roomSelectOptions = [
    { value: "auto", label: "Default Room" },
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
    >
      {failed && (
        <p className={s.concedeFailed} role="alert">
          Couldn’t concede.
        </p>
      )}
    </ConfirmationDialog>
  );
}
