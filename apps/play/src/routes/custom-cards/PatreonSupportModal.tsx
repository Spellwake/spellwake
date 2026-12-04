import { useEffect, useState, type ReactElement } from "react";
import { Bot, Link2, Users } from "@spellwake/ui/icons";
import {
  ActionButton,
  CustomCardFrame,
  Dialog,
  type CardFaceFrameInput,
} from "@spellwake/ui";
import * as s from "./custom-cards-studio.css";

export interface PatreonSupportModalProps {
  open: boolean;
  previewCard: CardFaceFrameInput;
  onClose: () => void;
  /** Auto-saves any dirty draft first, then initiates Patreon link / opens external browser on Tauri. */
  onConnectPatreon: () => Promise<void>;
}

export function PatreonSupportModal({
  open,
  previewCard,
  onClose,
  onConnectPatreon,
}: PatreonSupportModalProps): ReactElement | null {
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) setBusy(false);
  }, [open]);

  return (
    <Dialog
      open={open}
      title="Play Custom Cards in Open Play"
      subtitle="Creating, compiling, and exporting cards is free. Join the Adept tier or higher on Patreon to test against AI bots and host custom friend tables."
      size="wide"
      busy={busy}
      onClose={onClose}
      actions={
        <>
          <ActionButton disabled={busy} onClick={onClose}>
            Not now
          </ActionButton>
          <ActionButton
            emphasis="primary"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void onConnectPatreon().finally(() => setBusy(false));
            }}
          >
            {busy ? "Saving draft..." : "Connect Patreon"}
          </ActionButton>
        </>
      }
    >
      <div className={s.patreonModalBody}>
        <div
          style={{
            borderRadius: "12px",
            overflow: "hidden",
            boxShadow:
              "0 14px 36px rgba(0, 0, 0, 0.62), 0 0 0 1px rgba(243, 226, 183, 0.18)",
          }}
        >
          <CustomCardFrame input={previewCard} ariaLabel="Custom card preview" />
        </div>

        <div style={{ display: "flex", flexDirection: "column", justifyContent: "center" }}>
          <ul className={s.benefitList}>
            <li className={s.benefitItem}>
              <Bot size={18} className={s.benefitIcon} aria-hidden="true" />
              <span>Quick Test vs. Bot (let the bot pilot your custom card too)</span>
            </li>
            <li className={s.benefitItem}>
              <Users size={18} className={s.benefitIcon} aria-hidden="true" />
              <span>Host custom-card Open Play tables with friends</span>
            </li>
            <li className={s.benefitItem}>
              <Link2 size={18} className={s.benefitIcon} aria-hidden="true" />
              <span>Lend your Open Play decks so non-Patron friends can join</span>
            </li>
          </ul>
          <p
            style={{
              fontSize: "12.5px",
              color: "#968e80",
              marginTop: "12px",
              marginBottom: 0,
            }}
          >
            Your draft is saved before redirecting.
          </p>
        </div>
      </div>
    </Dialog>
  );
}
