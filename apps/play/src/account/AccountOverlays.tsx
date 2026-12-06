import type { ReactElement, RefObject } from "react";
import { useCallback } from "react";
import { atom, useAtom, useSetAtom } from "jotai";
import { useNavigate } from "react-router-dom";
import {
  parseAsString,
  parseAsStringLiteral,
  useQueryState,
} from "nuqs";
import { useAccount } from "../auth/AccountProvider";
import { endCurrentSession, type ApplicationServices } from "../auth/services";
import type { SourceGap } from "../decks/deck-sources";
import {
  ACCOUNT_SECTIONS,
  AccountSettingsDialog,
  type AccountSection,
} from "../routes/account/AccountSettingsDialog";
import { PublicProfileDialog } from "../routes/profile/PublicProfileDialog";
import {
  useConnectedAccountSettings,
  useConnectedPublicProfile,
  type RegisteredSession,
} from "./connected-account";
import { useConnectedCosmetics } from "../cosmetics/connected-cosmetics";
import {
  COSMETIC_VIEWS,
  CosmeticsDialog,
  type CosmeticView,
} from "../routes/cosmetics/CosmeticsDialog";
import {
  POLICY_SECTIONS,
  PolicyCommitmentDialog,
} from "../routes/policy/PolicyCommitmentDialog";
import { ReportBugDialog } from "../routes/account/ReportBugDialog";
import {
  captureViewportScreenshot,
  collectBugDiagnostics,
  type BugAttachment,
  type BugDiagnosticsSnapshot,
} from "../lib/bug-diagnostics";

/**
 * Account settings and a player's profile open over whatever screen the
 * person is on, and the address says which is open: `?account=` names the
 * section of Account settings, and `?player=` names whose profile. Closing
 * clears the address, so Back and a shared link both behave.
 */
const section = parseAsStringLiteral(ACCOUNT_SECTIONS);

const cosmeticView = parseAsStringLiteral(COSMETIC_VIEWS);
const policySection = parseAsStringLiteral(POLICY_SECTIONS);

const reportBugStateAtom = atom<{
  open: boolean;
  screenshot: BugAttachment | null;
  diagnostics: BugDiagnosticsSnapshot | null;
}>({ open: false, screenshot: null, diagnostics: null });

/**
 * Captures the current viewport screenshot and diagnostics snapshot the instant
 * "Report bug" is clicked, then opens the ReportBugDialog.
 */
export function useOpenReportBug(): () => void {
  const setReportBug = useSetAtom(reportBugStateAtom);
  return useCallback(() => {
    const diagnostics = collectBugDiagnostics();
    void captureViewportScreenshot().then((screenshot) => {
      setReportBug({ open: true, screenshot, diagnostics });
    });
  }, [setReportBug]);
}

/** Opens Policy & Commitment at Community agreement. `?policy=` names the section. */
export function useOpenPolicy(): () => void {
  const [, setSection] = useQueryState("policy", policySection);
  return () => void setSection("agreement");
}

/** Opens Cosmetics on the Owned view (or pre-switched to All for shop links). */
export function useOpenCosmetics(): {
  openCosmetics: () => void;
  openDefaults: () => void;
  openShop: () => void;
} {
  const [, setView] = useQueryState("cosmetics", cosmeticView);
  return {
    openCosmetics: () => void setView("owned"),
    openDefaults: () => void setView("owned"),
    openShop: () => void setView("all"),
  };
}

type Closable = {
  returnFocusRef: RefObject<HTMLElement | null>;
  onClose: () => void;
};
type CosmeticsProps = Closable & {
  view: CosmeticView;
  onViewChange: (view: CosmeticView) => void;
};
function AccountCosmetics(props: CosmeticsProps): ReactElement {
  return <CosmeticsDialog {...props} source={useConnectedCosmetics()} />;
}

/** Opens Account settings at Profile, which is what View profile leads to. */
export function useOpenAccountSettings(): () => void {
  const [, setSection] = useQueryState("account", section);
  return () => void setSection("profile");
}

type SettingsProps = {
  returnFocusRef: RefObject<HTMLElement | null>;
  section: AccountSection;
  onSectionChange: (section: AccountSection) => void;
  onClose: () => void;
};
function SignedInSettings({
  owner,
  services,
  ...props
}: SettingsProps & {
  owner: RegisteredSession;
  services: ApplicationServices;
}): ReactElement {
  const navigate = useNavigate();
  return (
    <AccountSettingsDialog
      {...props}
      source={useConnectedAccountSettings(owner, services)}
      onSignOut={() => {
        props.onClose();
        void endCurrentSession(services).then((ok) => {
          if (ok) void navigate("/sign-in", { replace: true });
        });
      }}
    />
  );
}
function AccountSettings(props: SettingsProps): ReactElement {
  const { state, services } = useAccount();
  if (state.status === "ready" && state.session.accountId && services)
    return (
      <SignedInSettings {...props} owner={state.session} services={services} />
    );
  const gap: SourceGap =
    state.status === "loading"
      ? "loading"
      : state.status === "signed_out"
        ? "signed-out"
        : state.status === "ready"
          ? "unregistered"
          : "unavailable";
  return <AccountSettingsDialog {...props} source={{ status: gap }} />;
}

function ConnectedProfile({
  playerId,
  owner,
  services,
  onClose,
}: {
  playerId: string;
  owner: RegisteredSession;
  services: ApplicationServices;
  onClose: () => void;
}): ReactElement {
  return (
    <PublicProfileDialog
      source={useConnectedPublicProfile(playerId, owner, services)}
      onClose={onClose}
    />
  );
}

function AccountProfile({
  playerId,
  onClose,
}: {
  playerId: string;
  onClose: () => void;
}): ReactElement {
  const { state, services } = useAccount();
  if (state.status === "ready" && state.session.accountId && services)
    return (
      <ConnectedProfile
        playerId={playerId}
        owner={state.session as RegisteredSession}
        services={services}
        onClose={onClose}
      />
    );
  return (
    <PublicProfileDialog
      source={{
        status: state.status === "loading" ? "loading" : "unavailable",
      }}
      onClose={onClose}
    />
  );
}

/** Mounted once by the application frame, for every signed-in screen. */
export function AccountOverlays({
  accountButton,
}: {
  /** The header's account control, where focus returns when a dialog closes. */
  accountButton: RefObject<HTMLElement | null>;
}): ReactElement {
  const [open, setOpen] = useQueryState("account", section);
  const [player, setPlayer] = useQueryState("player", parseAsString);
  const [view, setView] = useQueryState("cosmetics", cosmeticView);
  const [policy, setPolicy] = useQueryState("policy", policySection);
  const [reportBug, setReportBug] = useAtom(reportBugStateAtom);
  return (
    <>
      {reportBug.open && (
        <ReportBugDialog
          open={reportBug.open}
          initialScreenshot={reportBug.screenshot}
          initialDiagnostics={reportBug.diagnostics}
          returnFocusRef={accountButton}
          onClose={() =>
            setReportBug({ open: false, screenshot: null, diagnostics: null })
          }
        />
      )}
      {policy && (
        <PolicyCommitmentDialog
          returnFocusRef={accountButton}
          section={policy}
          onSectionChange={(next) => void setPolicy(next)}
          onClose={() => void setPolicy(null)}
        />
      )}
      {open && (
        <AccountSettings
          returnFocusRef={accountButton}
          section={open}
          onSectionChange={(next) => void setOpen(next)}
          onClose={() => void setOpen(null)}
        />
      )}
      {view && (
        <AccountCosmetics
          returnFocusRef={accountButton}
          view={view}
          onViewChange={(next) => void setView(next)}
          onClose={() => void setView(null)}
        />
      )}
      {player && (
        <AccountProfile
          playerId={player}
          onClose={() => void setPlayer(null)}
        />
      )}
    </>
  );
}
