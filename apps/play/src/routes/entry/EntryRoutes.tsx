import {
  useEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import {
  Navigate,
  useLocation,
  useNavigate,
  useSearchParams,
} from "react-router-dom";
import { isTauri } from "@tauri-apps/api/core";
import { toast } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import {
  DEFAULT_DESKTOP_CHALLENGE_ORIGIN,
  desktopCaptchaReturnUrl,
  isValidDesktopCaptchaNonce,
  requestDesktopCaptchaToken,
  type PendingDesktopCaptcha,
} from "../../auth/desktop-captcha";
import { sendEmailCode, verifyEmailCode } from "../../auth/email-code";
import {
  CODE_LENGTH,
  emailProblem,
  normalizeEmail,
  RESEND_WAIT_SECONDS,
} from "../../auth/entry-flow";
import {
  authDestination,
  beginProviderSignIn,
  browserAuthCallback,
  exchangeAuthReturn,
  NATIVE_AUTH_CALLBACK,
  parseAuthReturn,
  type SignInProvider,
} from "../../auth/oauth";
import { endCurrentSession } from "../../auth/services";
import {
  holdInvite,
  inviteLocation,
  readInvite,
  takeHeldInvite,
} from "../../data/room-invite";
import {
  holdTableInvite,
  readHeldTableInvite,
  readTableInvite,
  takeHeldTableInvite,
  tableInviteLocation,
} from "../../data/table-invite";
import { useConnectedOnboarding } from "../../play/connected-onboarding";
import {
  CodeScreen,
  DeletionPendingScreen,
  DesktopChallengeScreen,
  ReturnScreen,
  SignInScreen,
} from "./EntryScreens";

/**
 * Account entry wired to the Auth service and the application API. The
 * canonical account state decides where a person is: a browser return or an
 * accepted code is never treated as signed in until the API says so.
 */
const SIGN_IN = "/sign-in";
const ONBOARDING = "/onboarding";
/** How long an accepted provider return may take to appear as a session. */
const SESSION_WAIT_MS = 10_000;
/**
 * Where an allowed destination actually lands. Entry goes straight to the
 * final screen, because a redirect that leads to another redirect can stall
 * while the page between them is still leaving.
 */
const landing = (destination: string): string => {
  const table = readHeldTableInvite();
  if (table) return tableInviteLocation(table);
  return destination === "/collection" ? "/collection/decks" : destination;
};
const browserCallback = (): string =>
  browserAuthCallback(window.location.origin, import.meta.env.BASE_URL);

/**
 * True while the account has not settled into the app (auth still loading,
 * signed out, or onboarding still in progress / unresolved): the frame then
 * shows no navigation so the normal app never flashes before entry/onboarding.
 */
export function useIsEnteringAccount(): boolean {
  const { state } = useAccount();
  const onboarding = useConnectedOnboarding();
  if (state.status === "unconfigured") return false;
  if (state.status !== "ready" || state.session.accountId === null) {
    return true;
  }
  if (onboarding.state.status === "unavailable") return false;
  return (
    onboarding.state.status !== "ready" || !onboarding.state.data.completed
  );
}

/**
 * True for an account whose deletion is requested. It is held outside the app,
 * with no navigation, until the deletion finishes.
 */
export function useIsAccountRestricted(): boolean {
  const { state } = useAccount();
  return state.status === "ready" && state.session.state === "deletion_pending";
}

function DeletionPending(): ReactElement {
  const { services } = useAccount();
  const navigate = useNavigate();
  return (
    <DeletionPendingScreen
      onBack={() =>
        void (
          services ? endCurrentSession(services) : Promise.resolve(true)
        ).then(() => navigate(SIGN_IN, { replace: true }))
      }
    />
  );
}

/**
 * What the account's own state shows while it cannot yet be used: the neutral
 * check, or a return that failed. Back to sign in ends the tentative session.
 */
function AccountReturn(): ReactElement | null {
  const { state, services } = useAccount();
  const navigate = useNavigate();
  const location = useLocation();
  // A check that answers at once should not flash a card.
  const [isPatient, setIsPatient] = useState(true);
  useEffect(() => {
    const timer = window.setTimeout(() => setIsPatient(false), 350);
    return () => window.clearTimeout(timer);
  }, []);
  if (state.status === "loading" && isPatient) return null;
  if (state.status === "unavailable")
    return (
      <ReturnScreen
        state="unavailable"
        pending={state.pending}
        onReconnect={state.reconnect}
      />
    );
  return (
    <ReturnScreen
      state={state.status === "rejected" ? "original-method" : "checking"}
      onBack={() =>
        void (
          services ? endCurrentSession(services) : Promise.resolve(true)
        ).then(() => navigate(signInLocation(location), { replace: true }))
      }
    />
  );
}

function signInLocation({
  pathname,
  search,
}: {
  pathname: string;
  search: string;
}) {
  let target = pathname;
  if (pathname === "/match") target += search;
  if (pathname === SIGN_IN || pathname === "/sign-up")
    target = new URLSearchParams(search).get("next") ?? "";
  const next = authDestination(target);
  return next === target
    ? `${SIGN_IN}?next=${encodeURIComponent(next)}`
    : SIGN_IN;
}

/**
 * Lets a settled account through to the app. Everyone else is sent to the
 * entry step their account state calls for. A build with no application API
 * has no accounts and passes straight through to the local preview.
 */
export function AccountGate({ children }: { children: ReactNode }): ReactNode {
  const { state } = useAccount();
  const onboarding = useConnectedOnboarding();
  const location = useLocation();
  const navigate = useNavigate();
  const needsEntry = state.status === "signed_out" ||
    (state.status === "ready" && (!state.session.accountId ||
      (onboarding.state.status === "ready" && !onboarding.state.data.completed)));
  const isSettled = state.status === "ready" && !!state.session.accountId &&
    state.session.state !== "deletion_pending" &&
    (onboarding.state.status === "unavailable" ||
      (onboarding.state.status === "ready" && onboarding.state.data.completed));
  // Sign-in carries only a plain destination, so an invitation link opened
  // while signed out is kept in this tab and taken up once the account is in.
  useEffect(() => {
    if (!needsEntry) return;
    const invite = readInvite(location);
    const table = readTableInvite(location);
    if (table) {
      takeHeldInvite();
      holdTableInvite(table);
    } else if (invite) {
      takeHeldTableInvite();
      holdInvite(invite);
    }
  }, [needsEntry, location]);
  useEffect(() => {
    if (!isSettled) return;
    const table = takeHeldTableInvite();
    if (table) {
      if (!readTableInvite(location)) {
        void navigate(tableInviteLocation(table), { replace: true });
      }
      return;
    }
    const invite = takeHeldInvite();
    if (invite) void navigate(inviteLocation(invite), { replace: true });
  }, [isSettled, location, navigate]);
  if (state.status === "unconfigured") return children;
  if (state.status === "signed_out") {
    return <Navigate to={signInLocation(location)} replace />;
  }
  if (state.status === "ready") {
    if (state.session.state === "deletion_pending") return <DeletionPending />;
    if (!state.session.accountId) return <Navigate to={ONBOARDING} replace />;
    if (
      onboarding.state.status === "idle" ||
      onboarding.state.status === "loading"
    ) {
      // Wait quietly over the backdrop until onboarding status resolves so the
      // normal app never flashes before routing straight into onboarding.
      return null;
    }
    if (
      onboarding.state.status === "ready" &&
      !onboarding.state.data.completed &&
      location.pathname !== ONBOARDING
    ) {
      return <Navigate to={ONBOARDING} replace />;
    }
    return children;
  }
  return <AccountReturn />;
}

const TURNSTILE_SITE_KEY =
  (import.meta.env.VITE_TURNSTILE_SITE_KEY as string | undefined)?.trim() || "";

/** AE-01 to AE-03: providers, or an email and its one-time code. */
export function EntryRoute({
  mode,
}: {
  mode: "sign-in" | "sign-up";
}): ReactElement | null {
  const { state, services } = useAccount();
  const onboarding = useConnectedOnboarding();
  const navigate = useNavigate();
  const [parameters] = useSearchParams();
  const next = authDestination(parameters.get("next"));
  const [email, setEmail] = useState("");
  const [captchaToken, setCaptchaToken] = useState<string | null>(null);
  const [captchaResetNonce, setCaptchaResetNonce] = useState(0);
  /** The exact address a code was sent to, or null on the entry step. */
  const [sentTo, setSentTo] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<
    "sending" | "provider" | "checking" | "resending" | "verified" | null
  >(null);
  const [pendingProvider, setPendingProvider] = useState<SignInProvider | null>(
    null,
  );
  const [focusField, setFocusField] = useState(0);
  const [resendAt, setResendAt] = useState(0);
  const [now, setNow] = useState(() => Date.now());
  /** Answers to an attempt the person has since moved on from are ignored. */
  const attempt = useRef(0);
  /**
   * True while one operation is in flight. A ref, because two activations can
   * arrive before the next render and state alone would let both through.
   */
  const inFlight = useRef(false);
  const pendingCaptcha = useRef<PendingDesktopCaptcha | null>(null);
  const native = isTauri();
  const webTurnstileSiteKey = !native ? TURNSTILE_SITE_KEY || null : null;
  const needsNativeCaptcha = native && Boolean(TURNSTILE_SITE_KEY);
  const begin = (kind: NonNullable<typeof busy>): boolean => {
    if (inFlight.current) return false;
    inFlight.current = true;
    setBusy(kind);
    return true;
  };
  const end = (): void => {
    inFlight.current = false;
    setBusy(null);
    setPendingProvider(null);
  };
  useEffect(
    () => () => {
      attempt.current += 1;
      pendingCaptcha.current?.cancel();
      pendingCaptcha.current = null;
    },
    [],
  );
  useEffect(() => {
    if (resendAt <= now) return;
    const timer = window.setTimeout(() => setNow(Date.now()), 250);
    return () => window.clearTimeout(timer);
  }, [resendAt, now]);

  if (state.status === "ready") {
    if (!state.session.accountId) return <Navigate to={ONBOARDING} replace />;
    if (
      onboarding.state.status === "idle" ||
      onboarding.state.status === "loading"
    ) {
      return null;
    }
    if (
      onboarding.state.status === "ready" &&
      !onboarding.state.data.completed
    ) {
      return <Navigate to={ONBOARDING} replace />;
    }
    return <Navigate to={landing(next)} replace />;
  }
  // An accepted code, or a session found on arrival, waits on the account itself.
  if (
    busy === "verified" ||
    (state.status !== "signed_out" && state.status !== "unconfigured")
  )
    return state.status === "loading" && busy !== "verified" ? null : (
      <AccountReturn />
    );

  const live = services;
  const restartCooldown = (): void => {
    const start = Date.now();
    setNow(start);
    setResendAt(start + RESEND_WAIT_SECONDS * 1000);
  };
  async function acquireDesktopCaptcha(): Promise<string | null> {
    pendingCaptcha.current?.cancel();
    toast("Complete verification in your browser.");
    const request = requestDesktopCaptchaToken(
      DEFAULT_DESKTOP_CHALLENGE_ORIGIN,
    );
    pendingCaptcha.current = request;
    const token = await request.promise;
    if (pendingCaptcha.current === request) pendingCaptcha.current = null;
    return token;
  }
  async function send(): Promise<void> {
    const problem = emailProblem(email);
    if (problem) {
      setError(problem);
      setFocusField((value) => value + 1);
      return;
    }
    if (!live) {
      toast.error("Sign-in isn’t available right now.");
      return;
    }
    if (webTurnstileSiteKey && !captchaToken) {
      setError("Complete the verification check to continue.");
      return;
    }
    if (!begin("sending")) return;
    const address = normalizeEmail(email);
    const mine = ++attempt.current;
    let token: string | undefined = captchaToken ?? undefined;
    if (needsNativeCaptcha) {
      const resolved = await acquireDesktopCaptcha();
      if (mine !== attempt.current) return;
      if (!resolved) {
        end();
        setError("Verification didn’t complete. Try again.");
        return;
      }
      token = resolved;
    }
    const result = await sendEmailCode({ auth: live.auth }, address, token);
    if (mine !== attempt.current) return;
    end();
    if (webTurnstileSiteKey) {
      setCaptchaToken(null);
      setCaptchaResetNonce((n) => n + 1);
    }
    if (result !== "sent") {
      toast.error("Couldn’t send code.");
      return;
    }
    setError(null);
    setCode("");
    restartCooldown();
    setSentTo(address);
  }
  async function verify(candidate: string): Promise<void> {
    if (!live || sentTo === null || candidate.length !== CODE_LENGTH) return;
    if (!begin("checking")) return;
    const mine = ++attempt.current;
    const result = await verifyEmailCode(
      { auth: live.auth },
      sentTo,
      candidate,
    );
    if (mine !== attempt.current) return;
    if (result === "verified") {
      // The account provider now reads the canonical session and decides the destination.
      // The entry stays locked until it does.
      setBusy("verified");
      return;
    }
    end();
    if (result === "rejected") {
      setCode("");
      setError("Invalid or expired code.");
      setFocusField((value) => value + 1);
    } else toast.error("Couldn’t verify code.");
  }
  async function resend(): Promise<void> {
    if (!live || sentTo === null) return;
    if (webTurnstileSiteKey && !captchaToken) {
      setError("Complete the verification check to continue.");
      return;
    }
    if (!begin("resending")) return;
    const mine = ++attempt.current;
    let token: string | undefined = captchaToken ?? undefined;
    if (needsNativeCaptcha) {
      const resolved = await acquireDesktopCaptcha();
      if (mine !== attempt.current) return;
      if (!resolved) {
        end();
        toast.error("Couldn’t verify to resend code.");
        return;
      }
      token = resolved;
    }
    const result = await sendEmailCode({ auth: live.auth }, sentTo, token);
    if (mine !== attempt.current) return;
    end();
    if (webTurnstileSiteKey) {
      setCaptchaToken(null);
      setCaptchaResetNonce((n) => n + 1);
    }
    if (result !== "sent") {
      // No new countdown and no claim of success.
      toast.error("Couldn’t resend code.");
      return;
    }
    setCode("");
    setError(null);
    restartCooldown();
    toast.success("Code resent.");
  }
  async function openProvider(provider: SignInProvider): Promise<void> {
    if (!live) {
      toast.error("Sign-in isn’t available right now.");
      return;
    }
    if (!begin("provider")) return;
    setPendingProvider(provider);
    const native = isTauri();
    const mine = ++attempt.current;
    if (native) toast("Continue in your browser.");
    const isOpen = await beginProviderSignIn(
      live,
      provider,
      native ? NATIVE_AUTH_CALLBACK : browserCallback(),
      next,
      native,
    );
    if (mine !== attempt.current) return;
    // On the web the page is leaving. In the app the entry stays usable beside the browser.
    if (native || !isOpen) end();
    if (!isOpen) toast.error("Couldn’t start sign-in.");
  }

  if (sentTo !== null)
    return (
      <CodeScreen
        email={sentTo}
        code={code}
        error={error}
        isChecking={busy === "checking"}
        isResending={busy === "resending"}
        resendIn={Math.max(0, (resendAt - now) / 1000)}
        focusField={focusField}
        turnstileSiteKey={webTurnstileSiteKey}
        turnstileResetNonce={captchaResetNonce}
        onTurnstileToken={(token) => {
          setCaptchaToken(token);
          if (token) setError(null);
        }}
        onCodeChange={(value) => {
          setCode(value);
          setError(null);
          // Six digits submit once on their own. Verify stays as the fallback.
          if (value.length === CODE_LENGTH) void verify(value);
        }}
        onVerify={(value) => void verify(value)}
        onResend={() => void resend()}
        onChangeEmail={() => {
          // Back to the same mode with the address kept for correction.
          attempt.current += 1;
          pendingCaptcha.current?.cancel();
          pendingCaptcha.current = null;
          end();
          setSentTo(null);
          setCode("");
          setError(null);
        }}
      />
    );
  return (
    <SignInScreen
      mode={mode}
      email={email}
      error={error}
      isBusy={busy !== null}
      isSendingEmail={busy === "sending"}
      pendingProvider={pendingProvider}
      focusField={focusField}
      turnstileSiteKey={webTurnstileSiteKey}
      turnstileResetNonce={captchaResetNonce}
      onTurnstileToken={(token) => {
        setCaptchaToken(token);
        if (token) setError(null);
      }}
      onEmailChange={(value) => {
        setEmail(value);
        setError(null);
      }}
      onSubmitEmail={() => void send()}
      onProvider={(provider) => void openProvider(provider)}
      onSwitchMode={() =>
        void navigate({
          pathname: mode === "sign-in" ? "/sign-up" : SIGN_IN,
          search: parameters.has("next") ? `?next=${encodeURIComponent(next)}` : "",
        })
      }
    />
  );
}

/**
 * Browser Turnstile verification route for desktop email OTP sign-in.
 * Runs Turnstile on the canonical web origin and hands back a single-use token
 * via `com.spellwake.client://auth/captcha`.
 */
export function DesktopChallengeRoute(): ReactElement {
  const [parameters] = useSearchParams();
  const rawNonce = parameters.get("nonce");
  const nonce = isValidDesktopCaptchaNonce(rawNonce) ? rawNonce : null;
  const [returnUrl, setReturnUrl] = useState<string | null>(null);
  return (
    <DesktopChallengeScreen
      siteKey={TURNSTILE_SITE_KEY || null}
      nonce={nonce}
      returnUrl={returnUrl}
      onToken={(token) => {
        if (!token || !nonce) return;
        const url = desktopCaptchaReturnUrl(nonce, token);
        if (!url) return;
        setReturnUrl(url);
        window.location.assign(url);
      }}
    />
  );
}

/**
 * The browser's return from a provider. The code leaves the address before it
 * is exchanged, and success still waits on the canonical account.
 */
export function AuthCallbackRoute(): ReactElement {
  const { state, services } = useAccount();
  const navigate = useNavigate();
  const location = useLocation();
  const [returned] = useState(() =>
    parseAuthReturn(window.location.href, browserCallback()),
  );
  const [outcome, setOutcome] = useState<"exchanging" | "failed" | "done">(
    returned && services ? "exchanging" : "failed",
  );
  useEffect(() => {
    if (location.search) void navigate(location.pathname, { replace: true });
  }, [location.pathname, location.search, navigate]);
  useEffect(() => {
    if (!returned || !services) return;
    let isCurrent = true;
    void exchangeAuthReturn(services, returned).then((isExchanged) => {
      if (isCurrent) setOutcome(isExchanged ? "done" : "failed");
    });
    return () => {
      isCurrent = false;
    };
  }, [returned, services]);
  // An accepted exchange is not a session yet: the account provider reads it a
  // moment later. If it never does, the return has failed.
  const isAwaitingSession = outcome === "done" && state.status === "signed_out";
  useEffect(() => {
    if (!isAwaitingSession) return;
    const timer = window.setTimeout(
      () => setOutcome("failed"),
      SESSION_WAIT_MS,
    );
    return () => window.clearTimeout(timer);
  }, [isAwaitingSession]);
  if (outcome === "done" && returned && !isAwaitingSession)
    return <Navigate to={landing(returned.next)} replace />;
  return (
    <ReturnScreen
      state={outcome === "failed" ? "failed" : "checking"}
      onBack={() => void navigate(SIGN_IN, { replace: true })}
    />
  );
}

let hasReadLaunchReturn = false;
/**
 * The native app's return from a provider, which arrives as a deep link. It
 * sits outside the routed page so changing screens cannot replay it. Nothing
 * renders: an accepted return moves to its destination and the account gate
 * takes over.
 */
export function NativeAuthReturn(): null {
  const { services } = useAccount();
  const navigate = useNavigate();
  useEffect(() => {
    if (!isTauri() || !services) return;
    let isCurrent = true;
    let stop: (() => void) | undefined;
    const receive = (urls: readonly string[] | null, isLive: boolean): void => {
      for (const raw of urls ?? []) {
        const returned = parseAuthReturn(raw, NATIVE_AUTH_CALLBACK);
        if (!returned) continue;
        void exchangeAuthReturn(services, returned).then((isExchanged) => {
          if (!isCurrent) return;
          if (isExchanged)
            void navigate(landing(returned.next), { replace: true });
          // The link the app was launched with may be old, so only a live return reports failure.
          else if (isLive) void navigate("/auth/callback", { replace: true });
        });
      }
    };
    void import("@tauri-apps/plugin-deep-link")
      .then(async ({ getCurrent, onOpenUrl }) => {
        if (!hasReadLaunchReturn) {
          hasReadLaunchReturn = true;
          receive(await getCurrent(), false);
        }
        const unlisten = await onOpenUrl((urls) => receive(urls, true));
        if (isCurrent) stop = unlisten;
        else unlisten();
      })
      .catch(() => console.warn("native_auth code=listener_unavailable"));
    return () => {
      isCurrent = false;
      stop?.();
    };
  }, [services, navigate]);
  return null;
}
