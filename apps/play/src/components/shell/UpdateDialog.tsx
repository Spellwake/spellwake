import { useEffect, useState } from "react";
import { ActionButton, Dialog } from "@spellwake/ui";
import { RefreshCw } from "@spellwake/ui/icons";
import type { UpdateNotice } from "../../play/match-admission";
import { SpellwakeLogo } from "./SpellwakeLogo";
import * as s from "./update-dialog.css";

const messages = {
  "web-required": {
    title: "Update required",
    body: "Save your changes, then reload this tab to update Spellwake. If the update is still pending, close all Spellwake tabs and reopen the app.",
  },
  "manual-required": {
    title: "Update required",
    body: "Install the latest version of Spellwake before joining a new match or tournament.",
  },
  "tournament-active": {
    title: "Update required",
    body: "You can finish this tournament. Update Spellwake before joining a new match or tournament.",
  },
  "desktop-required": {
    title: "Update required",
    body: "Return to Decks to check for updates before joining a new match or tournament.",
  },
  unavailable: {
    title: "Can’t check for updates",
    body: "Check your connection, then try again.",
  },
  "download-failed": {
    title: "Download interrupted",
    body: "Spellwake couldn’t download the update. Check your connection and try again.",
  },
  downloading: {
    title: "Downloading update",
    body: "You can keep browsing. Return to Decks to install the update before your next match.",
  },
  ready: {
    title: "Update required",
    body: "Finish your current session and return to Decks. Spellwake will ask you to restart.",
  },
  installing: {
    title: "Installing update",
    body: "Wait for Spellwake to restart before joining a match.",
  },
  "install-failed": {
    title: "Update failed",
    body: "Spellwake couldn’t install the update. Restart the app to try again.",
  },
  restart: {
    title: "Restart required",
    body: "Restart Spellwake to finish updating before joining a match.",
  },
  installed: {
    title: "Update installed",
    body: "If Spellwake doesn’t restart automatically, close and reopen the app.",
  },
} satisfies Record<UpdateNotice, { title: string; body: string }>;

export type RestartPrompt = {
  deadline: number;
  postpone: () => void;
  restart: () => void;
};

function Countdown({ deadline }: { deadline: number }) {
  const remaining = () =>
    Math.max(0, Math.ceil((deadline - Date.now()) / 1000));
  const [seconds, setSeconds] = useState(remaining);
  useEffect(() => {
    const timer = window.setInterval(() => setSeconds(remaining()), 250);
    return () => window.clearInterval(timer);
  }, [deadline]);
  return (
    <span role="timer">
      Spellwake will restart in{" "}
      <strong className={s.time}>
        {seconds} {seconds === 1 ? "second" : "seconds"}
      </strong>
      .
    </span>
  );
}

type Props =
  | { notice: UpdateNotice; onDismiss: () => void }
  | { prompt: RestartPrompt; checking: boolean };

export function UpdateDialog(props: Props) {
  const automatic = "prompt" in props;
  const title = automatic ? "Update ready" : messages[props.notice].title;
  const busy = automatic && props.checking;
  return (
    <Dialog
      open
      size="compact"
      chrome="bare"
      className={s.dialog}
      title={title}
      showCloseButton={false}
      onClose={automatic ? props.prompt.postpone : props.onDismiss}
    >
      <div
        className={s.content}
        data-restart-prompt={automatic ? "" : undefined}
      >
        <div className={s.chamber}>
          <SpellwakeLogo
            mode="loader"
            active={
              busy ||
              (!automatic &&
                (props.notice === "downloading" ||
                  props.notice === "installing"))
            }
            className={s.mark}
          />
          <div className={s.heading} aria-hidden="true">
            {title}
          </div>
        </div>
        <div className={s.controls}>
          <p className={s.message}>
            {automatic ? (
              busy ? (
                "Checking for active matches and tournaments…"
              ) : (
                <Countdown deadline={props.prompt.deadline} />
              )
            ) : (
              messages[props.notice].body
            )}
          </p>
          <div className={s.actions}>
            {automatic ? (
              <>
                <ActionButton
                  className={s.secondaryAction}
                  treatment="form"
                  onClick={props.prompt.postpone}
                >
                  Later
                </ActionButton>
                <ActionButton
                  className={s.primaryAction}
                  treatment="form"
                  emphasis="primary"
                  icon={<RefreshCw className={s.restartIcon} />}
                  pending={busy}
                  onClick={props.prompt.restart}
                >
                  Restart now
                </ActionButton>
              </>
            ) : props.notice === "web-required" ? (
              <>
                <ActionButton
                  className={s.secondaryAction}
                  treatment="form"
                  onClick={props.onDismiss}
                >
                  Later
                </ActionButton>
                <ActionButton
                  className={s.primaryAction}
                  treatment="form"
                  emphasis="primary"
                  onClick={() => window.location.reload()}
                >
                  Reload tab
                </ActionButton>
              </>
            ) : (
              <ActionButton
                className={s.primaryAction}
                treatment="form"
                emphasis="primary"
                onClick={props.onDismiss}
              >
                Got it
              </ActionButton>
            )}
          </div>
        </div>
      </div>
    </Dialog>
  );
}
