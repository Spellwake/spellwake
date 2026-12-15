import { useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { useQueryClient } from "@tanstack/react-query";
import { ActionButton, Dialog } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../../data/account";
import { AccountGate } from "../entry/EntryRoutes";

const storage = "spellwake.kofi.claim";
const valid = /^[A-Za-z0-9_-]{43}$/;

function heldToken(): string {
  try {
    const held = JSON.parse(sessionStorage.getItem(storage) ?? "null");
    if (
      held?.until > Date.now() &&
      typeof held.token === "string" &&
      valid.test(held.token)
    )
      return held.token;
    sessionStorage.removeItem(storage);
  } catch {
    // A signed-in player can still claim when tab storage is disabled.
  }
  return "";
}

// Strip the fragment before the sign-in redirect. Only the path goes to OAuth.
export function KofiClaimRoute() {
  const { state } = useAccount();
  const { hash } = useLocation();
  const navigate = useNavigate();
  const [token, setToken] = useState(heldToken);
  useEffect(() => {
    if (!hash) return;
    const next = valid.test(hash.slice(1)) ? hash.slice(1) : "";
    setToken(next);
    try {
      sessionStorage.setItem(
        storage,
        JSON.stringify({
          token: next,
          until: Date.now() + 30 * 60_000,
        }),
      );
    } catch {
      // Reopen the email after signing in if tab storage is unavailable.
    }
    void navigate("/claim/kofi", { replace: true });
  }, [hash, navigate]);
  if (hash) return null;
  return (
    <AccountGate>
      <Claim
        key={state.status === "ready" ? state.session.sessionId : state.status}
        token={token}
      />
    </AccountGate>
  );
}

function Claim({ token }: { token: string }) {
  const { state, services } = useAccount();
  const owner = state.status === "ready" ? state.session : null;
  const summary = useAccountSummary();
  const navigate = useNavigate();
  const queries = useQueryClient();
  const [preview, setPreview] = useState<{
    names: string[];
    claimed: boolean;
  } | null>(null);
  const [confirm, setConfirm] = useState(false);
  const [failed, setFailed] = useState(!token);

  useEffect(() => {
    if (!owner || !services || !token) return;
    const controller = new AbortController();
    const { signal } = controller;
    void ownerBearer(services, owner)
      .then((bearer) =>
        services.api.claimKofi(bearer, { token, confirm }, signal),
      )
      .then((result) => {
        if (signal.aborted) return;
        if (result.status !== "success") {
          setFailed(true);
          return;
        }
        setPreview(result.data);
        if (result.data.claimed) {
          for (const key of ["cosmetics", "cosmetics-rich", "purchases"]) {
            void queries.invalidateQueries({
              queryKey: [key, owner.accountId, owner.sessionId],
            });
          }
          try {
            sessionStorage.removeItem(storage);
          } catch {
            /* tab only */
          }
        }
      })
      .catch(() => {
        if (!signal.aborted) setFailed(true);
      });
    return () => controller.abort();
  }, [owner, services, token, confirm, queries]);

  const close = () => {
    try {
      sessionStorage.removeItem(storage);
    } catch {
      /* tab only */
    }
    void navigate("/collection/decks", { replace: true });
  };
  const claimed = preview?.claimed;
  const pending = confirm && !claimed && !failed;
  const username = summary.data?.username;
  const error = failed || (!username && summary.isError);
  const names = preview?.names.join(", ");
  return (
    <Dialog
      open
      title="Claim cosmetics"
      size="compact"
      busy={pending}
      onClose={close}
      actions={
        claimed ? (
          <ActionButton
            emphasis="primary"
            onClick={() => {
              void navigate("/collection/decks?cosmetics=owned", {
                replace: true,
              });
            }}
          >
            View cosmetics
          </ActionButton>
        ) : !error && preview && username ? (
          <ActionButton
            emphasis="primary"
            pending={pending}
            onClick={() => setConfirm(true)}
          >
            Claim for {username}
          </ActionButton>
        ) : null
      }
    >
      <p role="status">
        {error
          ? "We couldn’t verify this order. Reopen the link from your checkout email. Links expire after 24 hours."
          : !preview || !username
            ? "Checking your Ko-fi order…"
            : claimed
              ? `Added to ${username}’s cosmetics — ${names}.`
              : `Add ${names} to ${username}? You can only claim this order once. To use a different account, sign in to it and reopen your email link.`}
      </p>
    </Dialog>
  );
}
