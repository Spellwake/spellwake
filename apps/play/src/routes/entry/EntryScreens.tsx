import {
  useEffect,
  useRef,
  useState,
  type FormEvent,
  type ReactElement,
  type ReactNode,
  type Ref,
} from "react";
import { ArrowLeft, ArrowRight, Download } from "@spellwake/ui/icons";
import { useMobileInstall } from "../../pwa/useMobileInstall";
import {
  ActionButton,
  EmailCodeEntry,
  ProviderActions,
  TextField,
} from "@spellwake/ui";
import type { SignInProvider } from "../../auth/oauth";
import { TurnstileWidget } from "../../auth/TurnstileWidget";
import { SpellwakeLogo } from "../../components/shell/SpellwakeLogo";
import {
  PolicyCommitmentDialog,
  type PolicySection,
} from "../policy/PolicyCommitmentDialog";
import * as s from "./entry.css";
import { entryLinks } from "./mobile-entry.css";
import { followEntryKeyboard } from "./entry-viewport";

/**
 * The account entry screens as plain presentation: what to show and what the
 * person did. Sending codes, opening providers and creating accounts belong to
 * the routes that render these. Copy and anatomy follow the approved
 * account-entry walkthrough (AE-01 to AE-07).
 */
const asset = (path: string): string => `${import.meta.env.BASE_URL}${path}`;
const PROVIDERS: readonly {
  id: SignInProvider;
  label: string;
  iconSrc: string;
}[] = [
  {
    id: "google",
    label: "Continue with Google",
    iconSrc: asset("entry/google.svg"),
  },
  {
    id: "apple",
    label: "Continue with Apple",
    iconSrc: asset("entry/apple.svg"),
  },
  {
    id: "discord",
    label: "Continue with Discord",
    iconSrc: asset("entry/discord.svg"),
  },
];

/**
 * Moves focus to a card's first text field when `signal` changes, and once on
 * arrival when `onArrival` is set. A field is refocused after a refused entry
 * so the correction starts where the problem is.
 */
function useFieldFocus(signal: number, onArrival: boolean) {
  const card = useRef<HTMLDivElement>(null);
  const seen = useRef<number | null>(null);
  useEffect(() => {
    const isArrival = seen.current === null;
    const isRepeat = seen.current === signal;
    seen.current = signal;
    if (isArrival ? !onArrival : isRepeat) return;
    card.current?.querySelector("input")?.focus();
  }, [signal, onArrival]);
  return card;
}

/** The card every entry screen shares: mark, heading, content, and a closing link. */
function EntryCard({
  title,
  lede,
  children,
  below,
  footer,
  cardRef,
  focusHeading = true,
  loadingMark = false,
}: {
  title: string;
  lede?: ReactNode;
  children?: ReactNode;
  below?: ReactNode;
  footer?: ReactNode;
  cardRef?: Ref<HTMLDivElement>;
  /** False where the screen sends focus to its field on arrival. */
  focusHeading?: boolean;
  /** Replaces the static mark with the animated Spellwake emblem loader. */
  loadingMark?: boolean;
}): ReactElement {
  const heading = useRef<HTMLHeadingElement>(null);
  const scene = useRef<HTMLElement>(null);
  // Load the interactive mark only after the first hover. Touch devices use the static mark.
  const [markHovered, setMarkHovered] = useState<boolean | null>(null);
  useEffect(() => scene.current ? followEntryKeyboard(scene.current) : undefined, []);
  // Each step is a new screen: move focus to its heading so it is announced.
  useEffect(() => {
    if (focusHeading) heading.current?.focus();
  }, [title, focusHeading]);
  const titleClass = !lede && !children
    ? `${s.title} ${s.titleSolo}`
    : lede
      ? `${s.title} ${s.titleWithLede}`
      : s.title;
  return (
    <section ref={scene} className={s.scene} aria-label="Account entry">
      <div key={title} className={s.stack}>
        <div className={s.card} ref={cardRef} data-entry-card>
          {loadingMark ? (
            <span className={s.markLoader} aria-hidden="true">
              <SpellwakeLogo active mode="loader" />
            </span>
          ) : (
            <span
              className={s.mark}
              aria-hidden="true"
              onPointerEnter={(event) => {
                if (event.pointerType === "mouse") setMarkHovered(true);
              }}
              onPointerLeave={() => {
                if (markHovered) setMarkHovered(false);
              }}
            >
              {markHovered === null ? (
                <img src={asset("logo.svg")} alt="" style={{ width: "100%", height: "100%" }} />
              ) : (
                <SpellwakeLogo active={markHovered} />
              )}
            </span>
          )}
          <h1
            ref={heading}
            tabIndex={-1}
            className={titleClass}
          >
            {title}
          </h1>
          {lede && <p className={s.lede}>{lede}</p>}
          {children}
          {below && <div className={s.cardFooter}>{below}</div>}
        </div>
      </div>
      {footer && <footer className={s.pageFooter}>{footer}</footer>}
    </section>
  );
}

export type SignInScreenProps = {
  mode: "sign-in" | "sign-up";
  email: string;
  /** The email field's error, in its own slot. */
  error: string | null;
  /** True while a code is being sent or a provider is opening. Choices lock; labels stay. */
  isBusy: boolean;
  /** True while sending the email OTP code (renders spinner inside submit button). */
  isSendingEmail?: boolean;
  /** Provider currently opening (renders spinner inside that provider button). */
  pendingProvider?: SignInProvider | null;
  /** Change this to send focus to the email field, as after a refused address. */
  focusField: number;
  /** Optional Cloudflare Turnstile site key; omitted in local dev. */
  turnstileSiteKey?: string | null;
  turnstileResetNonce?: number;
  isTurnstileReady?: boolean;
  onTurnstileToken?: (token: string | null) => void;
  onEmailChange: (email: string) => void;
  onSubmitEmail: () => void;
  onProvider: (provider: SignInProvider) => void;
  onSwitchMode: () => void;
};

/** AE-01 and AE-02: providers, or an email for a one-time code. */
export function SignInScreen({
  mode,
  email,
  error,
  isBusy,
  isSendingEmail = false,
  pendingProvider = null,
  focusField,
  turnstileSiteKey = null,
  turnstileResetNonce = 0,
  isTurnstileReady = true,
  onTurnstileToken,
  onEmailChange,
  onSubmitEmail,
  onProvider,
  onSwitchMode,
}: SignInScreenProps): ReactElement {
  const isSignUp = mode === "sign-up";
  const canSubmitEmail =
    !isBusy &&
    email.trim().length > 0 &&
    (!turnstileSiteKey || isTurnstileReady);
  const install = useMobileInstall();
  const card = useFieldFocus(focusField, false);
  const [policySection, setPolicySection] = useState<PolicySection | null>(
    null,
  );
  return (
    <>
      {install?.instructions}
      <EntryCard
        cardRef={card}
        title={isSignUp ? "Sign up for Spellwake" : "Sign in to Spellwake"}
        below={
          <div className={entryLinks}>
            <button type="button" className={s.link} onClick={onSwitchMode}>
              {isSignUp
                ? "Already have an account?"
                : "Don’t have an account?"}
              <span className={s.linkAccent}>
                {isSignUp ? "Sign in" : "Sign up"}
              </span>
              <ArrowRight aria-hidden="true" size={16} />
            </button>
            {install && (
              <button className={s.link} type="button" onClick={install.open}>
                <Download size={16} /> Install Spellwake
              </button>
            )}
          </div>
        }
        footer={
          <p className={s.fanContentNotice}>
            Spellwake is unofficial Fan Content permitted under the Fan Content
            Policy. Not approved/endorsed by Wizards. Portions of the materials
            used are property of Wizards of the Coast. ©Wizards of the Coast
            LLC.
          </p>
        }
      >
        <ProviderActions
          providers={PROVIDERS}
          disabled={isBusy}
          pendingId={pendingProvider}
          onChoose={onProvider}
        />
        <div className={s.or}>or</div>
        <form
          noValidate
          className={s.form}
          onSubmit={(event: FormEvent) => {
            event.preventDefault();
            if (canSubmitEmail) onSubmitEmail();
          }}
        >
          <TextField
            label="Email"
            className={s.field}
            type="email"
            name="email"
            autoComplete="email"
            autoCapitalize="none"
            spellCheck={false}
            enterKeyHint="send"
            placeholder="you@example.com"
            maxLength={254}
            value={email}
            onValueChange={onEmailChange}
            {...(error ? { error } : {})}
          />
          {turnstileSiteKey && onTurnstileToken ? (
            <TurnstileWidget
              siteKey={turnstileSiteKey}
              resetNonce={turnstileResetNonce}
              onToken={onTurnstileToken}
            />
          ) : null}
          <ActionButton
            type="submit"
            className={s.submit}
            disabled={!canSubmitEmail}
            pending={isSendingEmail}
          >
            {isSignUp ? "Sign up with Email" : "Login with Email"}
          </ActionButton>
        </form>
        <p className={s.consentNote}>
          By continuing, you agree to our{" "}
          <button
            type="button"
            className={s.consentLink}
            onClick={() => setPolicySection("privacy")}
          >
            Privacy Policy
          </button>{" "}
          and{" "}
          <button
            type="button"
            className={s.consentLink}
            onClick={() => setPolicySection("terms")}
          >
            Terms of Service
          </button>
          .
        </p>
      </EntryCard>
      {policySection !== null && (
        <PolicyCommitmentDialog
          section={policySection}
          onSectionChange={setPolicySection}
          onClose={() => setPolicySection(null)}
        />
      )}
    </>
  );
}

export type CodeScreenProps = {
  email: string;
  code: string;
  error: string | null;
  isChecking: boolean;
  /** True while a resend is in flight. */
  isResending: boolean;
  /** Seconds until another code may be requested. */
  resendIn: number;
  /** Change this to send focus back to the first slot, as after a refused code. */
  focusField: number;
  /** Optional Cloudflare Turnstile site key for web resend verification. */
  turnstileSiteKey?: string | null;
  turnstileResetNonce?: number;
  isTurnstileReady?: boolean;
  onTurnstileToken?: (token: string | null) => void;
  onCodeChange: (code: string) => void;
  onVerify: (code: string) => void;
  onResend: () => void;
  onChangeEmail: () => void;
};

/** AE-03: the six-digit code sent to an email. */
export function CodeScreen({
  email,
  code,
  error,
  isChecking,
  isResending,
  resendIn,
  focusField,
  turnstileSiteKey = null,
  turnstileResetNonce = 0,
  isTurnstileReady = true,
  onTurnstileToken,
  onCodeChange,
  onVerify,
  onResend,
  onChangeEmail,
}: CodeScreenProps): ReactElement {
  const card = useFieldFocus(focusField, true);
  return (
    <EntryCard
      cardRef={card}
      focusHeading={false}
      title="Enter your code"
      lede={<>We sent a 6-digit code to {email}</>}
      below={
        <button
          type="button"
          className={s.link}
          disabled={isChecking || isResending}
          onClick={onChangeEmail}
        >
          <ArrowLeft aria-hidden="true" size={16} />
          Use a different email
        </button>
      }
    >
      <EmailCodeEntry
        value={code}
        onChange={onCodeChange}
        onVerify={onVerify}
        onResend={onResend}
        // A resend in flight holds the button, as a running countdown does.
        resendIn={isResending ? Math.max(resendIn, 1) : resendIn}
        resendDisabled={Boolean(turnstileSiteKey) && !isTurnstileReady}
        pending={isChecking}
        {...(error ? { error } : {})}
      />
      {turnstileSiteKey && onTurnstileToken ? (
        <TurnstileWidget
          siteKey={turnstileSiteKey}
          resetNonce={turnstileResetNonce}
          onToken={onTurnstileToken}
        />
      ) : null}
    </EntryCard>
  );
}

/** Browser verification step opened by the desktop app for email OTP Turnstile checks. */
export function DesktopChallengeScreen({
  siteKey,
  nonce,
  returnUrl,
  onToken,
}: {
  siteKey: string | null;
  nonce: string | null;
  returnUrl: string | null;
  onToken: (token: string | null) => void;
}): ReactElement {
  if (!nonce || !siteKey) {
    return (
      <EntryCard
        title="Invalid verification link"
        lede="Return to Spellwake and request a new email sign-in code."
      />
    );
  }
  if (returnUrl) {
    return (
      <EntryCard
        title="Return to Spellwake"
        lede="Verification complete. You can close this tab once Spellwake opens."
      >
        <ActionButton
          className={s.submit}
          onClick={() => window.location.assign(returnUrl)}
        >
          Open Spellwake
        </ActionButton>
      </EntryCard>
    );
  }
  return (
    <EntryCard
      title="Verify to continue"
      lede="Complete this check to send your Spellwake sign-in code."
    >
      <TurnstileWidget siteKey={siteKey} resetNonce={0} onToken={onToken} />
    </EntryCard>
  );
}

/** An outage can retry the same session. Only a rejected return goes back. */
export function ReturnScreen(
  props:
    | { state: "checking" | "failed" | "original-method"; onBack: () => void }
    | { state: "unavailable"; pending: boolean; onReconnect: () => void },
): ReactElement {
  if (props.state === "unavailable")
    return (
      <EntryCard
        title="Can’t reach Spellwake"
        lede="We’ll keep trying to reconnect."
      >
        <ActionButton
          className={s.submit}
          pending={props.pending}
          onClick={props.onReconnect}
        >
          Reconnect
        </ActionButton>
      </EntryCard>
    );
  const { state, onBack } = props;
  if (state === "checking")
    return <EntryCard title="Signing you in" loadingMark />;
  return (
    <EntryCard
      title={
        state === "failed" ? "Couldn’t finish signing in" : "Sign in again"
      }
      {...(state === "original-method"
        ? { lede: "Use your original sign-in method." }
        : {})}
    >
      <ActionButton className={s.submit} onClick={onBack}>
        Back to sign in
      </ActionButton>
    </EntryCard>
  );
}

/**
 * What an account shows once its deletion is requested: it waits here, outside
 * the app, until the deletion finishes. Wording as approved for the requested
 * state (AS-R10), in the entry card's anatomy.
 */
export function DeletionPendingScreen({
  onBack,
}: {
  /** Ends this device's session. The deletion carries on without it. */
  onBack: () => void;
}): ReactElement {
  return (
    <EntryCard
      title="Deletion requested"
      lede="Waiting for committed activity to finish."
    >
      <ActionButton className={s.submit} onClick={onBack}>
        Back to sign in
      </ActionButton>
    </EntryCard>
  );
}
