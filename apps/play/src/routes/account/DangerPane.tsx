import { useEffect, useRef, useState, type ReactElement } from "react";
import { ArrowLeft } from "@spellwake/ui/icons";
import { ActionButton } from "@spellwake/ui";
import type { AccountSettingsSource } from "../../account/account-sources";
import { useCommand, type useNotice } from "./operation";
import * as s from "./account-modal.css";

type Deletion = Extract<AccountSettingsSource, { status: "ready" }>["deletion"];

/** In-place Danger Zone sub-view with inline guarded confirmation for deletion. */
export function DangerPane({
  deletion,
  onBusyChange,
  onBack,
  say,
  clear,
}: {
  deletion: Deletion;
  onBusyChange: (isBusy: boolean) => void;
  onBack: () => void;
  say: ReturnType<typeof useNotice>["say"];
  clear: () => void;
}): ReactElement {
  const [isConfirming, setIsConfirming] = useState(false);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const command = useCommand();

  useEffect(() => {
    onBusyChange(command.isBusy);
  }, [command.isBusy, onBusyChange]);

  useEffect(() => {
    return () => onBusyChange(false);
  }, [onBusyChange]);

  useEffect(() => {
    if (isConfirming) {
      cancelRef.current?.focus({ preventScroll: true });
    }
  }, [isConfirming]);

  const handleConfirm = (): void => {
    say("Requesting deletion…", "working");
    void command.run(deletion.request).then((outcome) => {
      if (outcome?.status === "success") {
        clear();
        setIsConfirming(false);
      } else if (outcome) {
        say(outcome.message);
      }
    });
  };

  return (
    <>
      <header className={s.subViewHeader}>
        <button
          type="button"
          className={s.backButton}
          disabled={command.isBusy}
          onClick={onBack}
        >
          <ArrowLeft aria-hidden="true" size={16} strokeWidth={1.9} />
          Account
        </button>
        <span className={s.subViewDivider} aria-hidden="true" />
        <h3 className={s.subViewTitle}>Danger zone</h3>
      </header>

      <div className={s.subViewBody}>
        <div className={s.dangerCard}>
          <div className={s.dangerCardRow}>
            <div className={s.dangerCopy}>
              <h4 className={s.dangerTitle}>Delete account</h4>
              <p className={s.quietText}>
                Permanently removes your account, collection, packs, and coins.
              </p>
            </div>
            {!isConfirming && (
              <ActionButton
                className={s.dangerAction}
                onClick={() => setIsConfirming(true)}
              >
                Delete account
              </ActionButton>
            )}
          </div>

          {isConfirming && (
            <div className={s.dangerConfirmBar} role="alert">
              <p className={s.bodyText}>This cannot be undone.</p>
              <div className={s.dangerConfirmActions}>
                <ActionButton
                  ref={cancelRef}
                  treatment="compact-form"
                  disabled={command.isBusy}
                  onClick={() => setIsConfirming(false)}
                >
                  Cancel
                </ActionButton>
                <ActionButton
                  className={s.dangerConfirm}
                  pending={command.isBusy}
                  onClick={handleConfirm}
                >
                  Confirm delete
                </ActionButton>
              </div>
            </div>
          )}
        </div>
      </div>
    </>
  );
}
