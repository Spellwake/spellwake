import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useRef,
  type ReactElement,
  type RefObject,
} from "react";
import { atom, useAtom, useSetAtom } from "jotai";
import { useMenuOpening } from "../audio/use-interface-audio";
import { useLocation, useNavigate } from "react-router-dom";
import {
  parseAsString,
  parseAsStringLiteral,
  useQueryState,
  useQueryStates,
} from "nuqs";
import { useAccount } from "../auth/AccountProvider";
import { endCurrentSession, type ApplicationServices } from "../auth/services";
import type { SourceGap } from "../decks/deck-sources";
import type { AccountSection } from "../routes/account/AccountSettingsDialog";
import {
  useConnectedAccountSettings,
  useConnectedPublicProfile,
  type RegisteredSession,
} from "./connected-account";
import { useConnectedCosmetics } from "../cosmetics/connected-cosmetics";
import type { CosmeticView } from "../routes/cosmetics/CosmeticsDialog";
import {
  DEFAULT_POLICY_SECTION,
  POLICY_SECTIONS,
} from "@spellwake/ui/policy/sections";
import {
  captureViewportScreenshot,
  collectBugDiagnostics,
  type BugAttachment,
  type BugDiagnosticsSnapshot,
} from "../lib/bug-diagnostics";

import { OverlayErrorBoundary } from "../components/OverlayErrorBoundary";
import { loadWithRetry } from "../routes/route-preload";

// Lazy-load heavy account/cosmetics/profile/policy dialogs so AppShell never
// bundles ~500 KB of 3D dice/sleeve/playmat code into initial startup routes.
const LazyAccountSettingsDialog = lazy(
  loadWithRetry(() =>
    import("../routes/account/AccountSettingsDialog").then((m) => ({
      default: m.AccountSettingsDialog,
    })),
  ),
);
const LazyPublicProfileDialog = lazy(
  loadWithRetry(() =>
    import("../routes/profile/PublicProfileDialog").then((m) => ({
      default: m.PublicProfileDialog,
    })),
  ),
);
const LazyCosmeticsDialog = lazy(
  loadWithRetry(() =>
    import("../routes/cosmetics/CosmeticsDialog").then((m) => ({
      default: m.CosmeticsDialog,
    })),
  ),
);
const LazyPolicyCommitmentDialog = lazy(
  loadWithRetry(() =>
    import("../routes/policy/PolicyCommitmentDialog").then((m) => ({
      default: m.PolicyCommitmentDialog,
    })),
  ),
);
const LazyReportBugDialog = lazy(
  loadWithRetry(() =>
    import("../routes/account/ReportBugDialog").then((m) => ({
      default: m.ReportBugDialog,
    })),
  ),
);

const ACCOUNT_SECTIONS: readonly AccountSection[] = [
  "profile",
  "patreon",
  "billing",
  "account",
];
const COSMETIC_VIEWS: readonly CosmeticView[] = ["owned", "all", "shop"];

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

const OVERLAY_MUTUAL_EXCLUSION = {
  account: section,
  cosmetics: cosmeticView,
  policy: policySection,
  messages: parseAsString,
  player: parseAsString,
};

/** Opens Policy & Commitment at Community agreement. `?policy=` names the section. */
export function useOpenPolicy(): () => void {
  const [, setOverlays] = useQueryStates(OVERLAY_MUTUAL_EXCLUSION);
  return () =>
    void setOverlays({
      policy: DEFAULT_POLICY_SECTION,
      messages: null,
      player: null,
    });
}

/** Opens Cosmetics on the Owned view (or pre-switched to All for shop links). */
export function useOpenCosmetics(): {
  openCosmetics: () => void;
  openShop: () => void;
} {
  const [, setOverlays] = useQueryStates(OVERLAY_MUTUAL_EXCLUSION);
  return {
    openCosmetics: () =>
      void setOverlays({ cosmetics: "owned", messages: null, player: null }),
    openShop: () =>
      void setOverlays({ cosmetics: "all", messages: null, player: null }),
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
  return <LazyCosmeticsDialog {...props} source={useConnectedCosmetics()} />;
}

/** Opens Account settings at Profile, which is what View profile leads to. */
export function useOpenAccountSettings(): () => void {
  const [, setOverlays] = useQueryStates(OVERLAY_MUTUAL_EXCLUSION);
  return () =>
    void setOverlays({ account: "profile", messages: null, player: null });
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
    <LazyAccountSettingsDialog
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
  return <LazyAccountSettingsDialog {...props} source={{ status: gap }} />;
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
    <LazyPublicProfileDialog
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
    <LazyPublicProfileDialog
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
  playMenu,
}: {
  playMenu: () => void;
  /** The header's account control, where focus returns when a dialog closes. */
  accountButton: RefObject<HTMLElement | null>;
}): ReactElement {
  const { pathname } = useLocation();
  const prevPathnameRef = useRef(pathname);
  const [open, setOpen] = useQueryState("account", section);
  const [player, setPlayer] = useQueryState("player", parseAsString);
  const [view, setView] = useQueryState("cosmetics", cosmeticView);
  useMenuOpening(open !== null, playMenu);
  useMenuOpening(view !== null, playMenu);
  const [policy, setPolicy] = useQueryState("policy", policySection);
  const [reportBug, setReportBug] = useAtom(reportBugStateAtom);
  useEffect(() => {
    if (prevPathnameRef.current === pathname) return;
    prevPathnameRef.current = pathname;
    if (
      player &&
      typeof window !== "undefined" &&
      !new URLSearchParams(window.location.search).has("player")
    ) {
      void setPlayer(null);
    }
  }, [pathname, player, setPlayer]);
  return (
    <>
      {reportBug.open && (
        <OverlayErrorBoundary
          label="bug report"
          onClose={() =>
            setReportBug({ open: false, screenshot: null, diagnostics: null })
          }
        >
          <Suspense fallback={null}>
            <LazyReportBugDialog
              open={reportBug.open}
              initialScreenshot={reportBug.screenshot}
              initialDiagnostics={reportBug.diagnostics}
              returnFocusRef={accountButton}
              onClose={() =>
                setReportBug({ open: false, screenshot: null, diagnostics: null })
              }
            />
          </Suspense>
        </OverlayErrorBoundary>
      )}
      {policy && (
        <OverlayErrorBoundary
          label="policy"
          onClose={() => void setPolicy(null)}
        >
          <Suspense fallback={null}>
            <LazyPolicyCommitmentDialog
              returnFocusRef={accountButton}
              section={policy}
              onSectionChange={(next) => void setPolicy(next)}
              onClose={() => void setPolicy(null)}
            />
          </Suspense>
        </OverlayErrorBoundary>
      )}
      {open && (
        <OverlayErrorBoundary
          label="account settings"
          onClose={() => void setOpen(null)}
        >
          <Suspense fallback={null}>
            <AccountSettings
              returnFocusRef={accountButton}
              section={open}
              onSectionChange={(next) => void setOpen(next)}
              onClose={() => void setOpen(null)}
            />
          </Suspense>
        </OverlayErrorBoundary>
      )}
      {view && (
        <OverlayErrorBoundary
          label="cosmetics"
          onClose={() => void setView(null)}
        >
          <Suspense fallback={null}>
            <AccountCosmetics
              returnFocusRef={accountButton}
              view={view}
              onViewChange={(next) => void setView(next)}
              onClose={() => void setView(null)}
            />
          </Suspense>
        </OverlayErrorBoundary>
      )}
      {player && (
        <OverlayErrorBoundary
          label="player profile"
          onClose={() => void setPlayer(null)}
        >
          <Suspense fallback={null}>
            <AccountProfile
              playerId={player}
              onClose={() => void setPlayer(null)}
            />
          </Suspense>
        </OverlayErrorBoundary>
      )}
    </>
  );
}
