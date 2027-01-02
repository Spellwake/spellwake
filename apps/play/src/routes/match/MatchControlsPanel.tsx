import { useEffect, useRef, useState, type ReactElement } from "react";
import { useAtomValue, useSetAtom } from "jotai";
import { AnimatePresence, motion } from "motion/react";
import { ChevronDown, RotateCcw, X } from "@spellwake/ui/icons";
import { RadioGroup, SelectMenu, SettingSwitch, toast } from "@spellwake/ui";
import {
  DEFAULT_MATCH_CONTROLS,
  GAMEPAD_GLYPH_OPTIONS,
  MATCH_CONTROL_DEFINITIONS,
  captureControlChordOnKeyUp,
  captureKeyBindingOnKeyDown,
  formatKeyBinding,
  hasCustomMatchControls,
  isMatchControlCustomized,
  isMatchGamepadControlCustomized,
  matchControlsAtom,
  parseGamepadGlyphOverride,
  activeControlsAtom,
  rebindMatchControl,
  rebindMatchGamepadControl,
  resetMatchControl,
  resetMatchGamepadControl,
  type GamepadBinding,
  type KeyBinding,
  type MatchControlActionId,
  type MatchControlDefinition,
} from "../../match/controls";
import {
  formatControllerFamilyLabel,
  formatGamepadBinding,
  type ControllerGlyphFamily,
} from "../../match/gamepad-profiles";
import {
  enterGamepadCapture,
  listenForGamepadBindingCapture,
  useConnectedControllers,
} from "../../match/use-match-gamepad";
import * as account from "../account/account-modal.css";
import * as s from "./match.css";

type ControlInputDevice = "keyboard" | "controller";

const SECTIONS: readonly {
  group: MatchControlDefinition["group"];
  title: string;
  hint?: string;
}[] = [
  { group: "gameplay", title: "Priority" },
  { group: "table", title: "Table" },
  { group: "camera", title: "Camera", hint: "Tap to switch seats or hold to peek." },
  { group: "navigation", title: "Menus and builders" },
];

/** Shared keyboard and controller settings for the account and in-match dialogs. */
export function MatchControlsPanel({
  active,
  standalone = false,
}: {
  readonly standalone?: boolean;
  /** True while the Controls tab is visible inside an open Settings dialog. */
  readonly active: boolean;
}): ReactElement {
  const store = useSetAtom(matchControlsAtom);
  const controls = useAtomValue(activeControlsAtom);
  const controllers = useConnectedControllers();
  const primaryController = controllers[0] ?? null;

  const [device, setDevice] = useState<ControlInputDevice>("keyboard");
  const [advanced, setAdvanced] = useState(false);
  const [listeningAction, setListeningAction] =
    useState<MatchControlActionId | null>(null);

  const controlsRef = useRef(controls);
  controlsRef.current = controls;
  const storeRef = useRef(store);
  storeRef.current = store;

  useEffect(() => {
    if (!active) {
      setAdvanced(false);
      setListeningAction(null);
    }
  }, [active]);

  // Keyboard rebinding capture loop
  useEffect(() => {
    if (!listeningAction || device !== "keyboard") return;

    const stopPadInput = enterGamepadCapture();
    const pendingCtrl = {
      down: false,
      shiftSeen: false,
      otherKeyPressed: false,
    };

    const commit = (binding: KeyBinding) => {
      const result = rebindMatchControl(
        controlsRef.current,
        listeningAction,
        binding,
      );
      storeRef.current(result.config);
      setListeningAction(null);
      if (result.clearedActions.length > 0) {
        const names = result.clearedActions.map((def) => def.label).join(", ");
        toast(`Reassigned from ${names}.`, { id: "controls-reassigned" });
      }
    };

    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat) return;

      // Escape cancels listening without closing the Settings dialog.
      if (
        event.key === "Escape" &&
        !event.ctrlKey &&
        !event.shiftKey &&
        !event.altKey &&
        !event.metaKey
      ) {
        setListeningAction(null);
        return;
      }

      if (event.key === "Control") {
        pendingCtrl.down = true;
        pendingCtrl.shiftSeen = event.shiftKey;
        pendingCtrl.otherKeyPressed = false;
        return;
      }
      if (pendingCtrl.down && event.key === "Shift") {
        pendingCtrl.shiftSeen = true;
        return;
      }

      const captured = captureKeyBindingOnKeyDown(event);
      if (!captured) return;
      if (pendingCtrl.down) {
        pendingCtrl.otherKeyPressed = true;
      }
      commit(captured);
    };

    const onKeyUp = (event: KeyboardEvent) => {
      if (event.key !== "Control" || !pendingCtrl.down) return;
      event.preventDefault();
      event.stopPropagation();
      const { shiftSeen, otherKeyPressed } = pendingCtrl;
      pendingCtrl.down = false;
      pendingCtrl.shiftSeen = false;
      pendingCtrl.otherKeyPressed = false;
      if (otherKeyPressed) return;
      commit(captureControlChordOnKeyUp(shiftSeen));
    };

    const onBlur = () => {
      setListeningAction(null);
    };

    window.addEventListener("keydown", onKeyDown, { capture: true });
    window.addEventListener("keyup", onKeyUp, { capture: true });
    window.addEventListener("blur", onBlur);
    return () => {
      stopPadInput();
      window.removeEventListener("keydown", onKeyDown, { capture: true });
      window.removeEventListener("keyup", onKeyUp, { capture: true });
      window.removeEventListener("blur", onBlur);
    };
  }, [listeningAction, device]);

  // Native Web Gamepad API rebinding capture loop
  useEffect(() => {
    if (!listeningAction || device !== "controller") return;

    const commit = (binding: GamepadBinding) => {
      const result = rebindMatchGamepadControl(
        controlsRef.current,
        listeningAction,
        binding,
      );
      storeRef.current(result.config);
      setListeningAction(null);
      if (result.clearedActions.length > 0) {
        const names = result.clearedActions.map((def) => def.label).join(", ");
        toast(`Reassigned from ${names}.`, { id: "controls-reassigned" });
      }
    };

    const cancelOnEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      setListeningAction(null);
    };
    const onBlur = () => setListeningAction(null);

    const stopCapture = listenForGamepadBindingCapture(commit);
    window.addEventListener("keydown", cancelOnEscape, { capture: true });
    window.addEventListener("blur", onBlur);
    return () => {
      stopCapture();
      window.removeEventListener("keydown", cancelOnEscape, { capture: true });
      window.removeEventListener("blur", onBlur);
    };
  }, [listeningAction, device]);

  const effectiveGlyphFamily: ControllerGlyphFamily =
    controls.gamepadGlyphOverride === "auto"
      ? (primaryController?.family ?? "xbox")
      : controls.gamepadGlyphOverride;

  const controllerSummary = primaryController
    ? controllers.length > 1
      ? `${primaryController.displayName} (+${controllers.length - 1})`
      : primaryController.displayName
    : "Press any button to connect";

  const renderRow = (def: MatchControlDefinition): ReactElement => {
    const entry = controls.bindings[def.id];
    const listening = listeningAction === def.id;
    const isKeyboard = device === "keyboard";
    const customized = isKeyboard
      ? isMatchControlCustomized(controls, def.id)
      : isMatchGamepadControlCustomized(controls, def.id);
    const currentBinding = isKeyboard ? entry.keyboard : entry.gamepad ?? null;
    const labelText = listening
      ? isKeyboard
        ? "Press key…"
        : "Press button…"
      : isKeyboard
        ? [entry.keyboard, entry.secondaryKeyboard].filter(Boolean).map(key => formatKeyBinding(key!)).join(" / ") || "Unbound"
        : formatGamepadBinding(entry.gamepad, effectiveGlyphFamily);

    return (
      <div key={def.id} className={s.keybindRow}>
        <span className={account.rowTitle}>{def.label}</span>
        <span className={s.keybindActions}>
          {currentBinding && !listening && (
            <button
              type="button"
              className={s.keybindReset}
              aria-label={`Clear ${def.label} binding`}
              onClick={() => {
                setListeningAction(null);
                store(isKeyboard
                  ? rebindMatchControl(controls, def.id, null).config
                  : rebindMatchGamepadControl(controls, def.id, null).config);
              }}
            >
              <X size={14} strokeWidth={1.8} aria-hidden="true" />
            </button>
          )}
          {customized && (
            <button
              type="button"
              className={s.keybindReset}
              aria-label={`Reset ${def.label} to default`}
              onClick={() => {
                setListeningAction(null);
                store(
                  isKeyboard
                    ? resetMatchControl(controls, def.id)
                    : resetMatchGamepadControl(controls, def.id),
                );
              }}
            >
              <RotateCcw size={14} strokeWidth={1.8} aria-hidden="true" />
            </button>
          )}
          <button
            type="button"
            className={s.keybindButton}
            data-listening={listening ? "true" : undefined}
            data-unbound={!listening && !currentBinding ? "true" : undefined}
            aria-pressed={listening}
            aria-label={`${def.label}: ${labelText}`}
            onClick={() =>
              setListeningAction((current) =>
                current === def.id ? null : def.id,
              )
            }
          >
            {labelText}
          </button>
        </span>
      </div>
    );
  };

  const anyCustomized = hasCustomMatchControls(controls);

  return (
    <div className={s.settingGroup} role={standalone ? "group" : "tabpanel"} aria-label="Controls">
      <RadioGroup
        treatment="segmented"
        label="Input device"
        value={device}
        onValueChange={(next) => {
          setListeningAction(null);
          setAdvanced(false);
          setDevice(next);
        }}
        options={[
          { value: "keyboard", label: "Keyboard" },
          { value: "controller", label: "Controller" },
        ]}
      />

      {device === "controller" && (
        <section className={s.settingSection} aria-label="Device">
          <h3 className={s.settingHeading}>Device</h3>
          <div className={account.rowList}>
            <div className={account.staticRow}>
              <span className={account.rowTitle}>
                {primaryController
                  ? formatControllerFamilyLabel(primaryController.family)
                  : "Controller"}
              </span>
              <span
                className={s.controllerStatusValue}
                data-connected={primaryController ? "true" : "false"}
              >
                {controllerSummary}
              </span>
            </div>
            <div className={account.staticRow}>
              <span className={account.rowTitle}>Vibration</span>
              <SettingSwitch
                label="Controller vibration"
                checked={controls.gamepadVibration}
                onCheckedChange={(gamepadVibration) => {
                  setListeningAction(null);
                  store({ ...controls, gamepadVibration });
                }}
              />
            </div>
            <button
              type="button"
              className={account.interactiveRow}
              aria-expanded={advanced}
              onClick={() => {
                setListeningAction(null);
                setAdvanced((open) => !open);
              }}
            >
              <span className={account.rowTitle}>Advanced</span>
              <ChevronDown
                className={account.chevronIcon}
                aria-hidden="true"
                size={18}
                strokeWidth={1.8}
                style={{
                  transform: advanced ? "rotate(0deg)" : "rotate(-90deg)",
                  transition: "transform 200ms cubic-bezier(0.22, 1, 0.36, 1)",
                }}
              />
            </button>
            <AnimatePresence initial={false}>
              {advanced && (
                <motion.div
                  key="controller-advanced-body"
                  className={s.advancedBody}
                  initial={{ height: 0, opacity: 0, overflow: "hidden" }}
                  animate={{
                    height: "auto",
                    opacity: 1,
                    transitionEnd: { overflow: "visible" },
                  }}
                  exit={{ height: 0, opacity: 0, overflow: "hidden" }}
                  transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
                >
                  <div className={account.staticRow}>
                    <span className={account.rowTitle}>Button prompts</span>
                    <span className={s.settingControl}>
                      <SelectMenu
                        label="Controller button prompts"
                        value={controls.gamepadGlyphOverride}
                        options={GAMEPAD_GLYPH_OPTIONS}
                        onValueChange={(value) => {
                          setListeningAction(null);
                          store({
                            ...controls,
                            gamepadGlyphOverride: parseGamepadGlyphOverride(value),
                          });
                        }}
                      />
                    </span>
                  </div>
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        </section>
      )}

      {SECTIONS.map(({ group, title, hint }) => (
        <section key={group} className={s.settingSection} aria-label={title}>
          <h3 className={s.settingHeading}>{title}</h3>
          {hint && <p className={s.cameraHint}>{hint}</p>}
          <div className={account.rowList}>
            {MATCH_CONTROL_DEFINITIONS.filter((def) => def.group === group).map(renderRow)}
          </div>
        </section>
      ))}

      <div className={s.controlsFooter}>
        <button
          type="button"
          className={s.controlsResetAll}
          disabled={!anyCustomized}
          onClick={() => {
            setListeningAction(null);
            store(DEFAULT_MATCH_CONTROLS);
            toast("Controls reset to defaults.", { id: "controls-reset" });
          }}
        >
          <RotateCcw size={14} strokeWidth={1.8} aria-hidden="true" />
          Reset defaults
        </button>
      </div>
    </div>
  );
}
