import { useEffect, useRef, useState, type ReactElement } from "react";
import { ArrowLeft } from "@spellwake/ui/icons";
import { ActionButton, ConfirmationDialog } from "@spellwake/ui";
import type { AccountSettingsSource } from "../../account/account-sources";
import { useCommand, type useNotice } from "./operation";
import * as s from "./account-modal.css";

type Deletion = Extract<AccountSettingsSource, { status: "ready" }>["deletion"];

/** In-place Danger Zone sub-view with canonical ConfirmationDialog for deletion. */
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
  const deleteButtonRef = useRef<HTMLButtonElement>(null);
  const command = useCommand();

  useEffect(() => {
    onBusyChange(command.isBusy);
  }, [command.isBusy, onBusyChange]);

  useEffect(() => {
    return () => onBusyChange(false);
  }, [onBusyChange]);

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
            <ActionButton
              ref={deleteButtonRef}
              className={s.dangerAction}
              disabled={command.isBusy}
              onClick={() => setIsConfirming(true)}
            >
              Delete account
            </ActionButton>
          </div>
        </div>
      </div>

      <ConfirmationDialog
        open={isConfirming}
        title="Delete account"
        description="Permanently removes your account, collection, packs, and coins. This cannot be undone."
        cancelLabel="Cancel"
        confirmLabel="Confirm delete"
        tone="danger"
        pending={command.isBusy}
        returnFocusRef={deleteButtonRef}
        onCancel={() => setIsConfirming(false)}
        onConfirm={handleConfirm}
      />
    </>
  );
}
