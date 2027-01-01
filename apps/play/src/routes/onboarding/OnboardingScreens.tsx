import {
  useEffect,
  useRef,
  type FormEvent,
  type ReactElement,
  type ReactNode,
} from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowRight,
  ArrowUpRight,
  Check,
  Globe,
  Toolbox,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  TextField,
  designPixels,
  useAllowsControlMotion,
} from "@spellwake/ui";
import {
  formatMagicColorCode,
  type FoundationsHalfColor,
  type OnboardingReferralSource,
} from "@spellwake/application-contracts";
import { SpellwakeLogo } from "../../components/shell/SpellwakeLogo";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { motionLanguage as m } from "../../lib/motion";
import {
  FOUNDATIONS_HALVES,
  REFERRAL_OPTIONS,
} from "../../play/foundations-starters";
import * as entry from "../entry/entry.css";
import { followEntryKeyboard } from "../entry/entry-viewport";
import "../entry/mobile-entry.css";
import * as s from "./onboarding.css";

export type OnboardingStep = "username" | "modes" | "starter" | "referral";

const STEPS: readonly OnboardingStep[] = [
  "username",
  "modes",
  "starter",
  "referral",
];

/**
 * True when a step-wide shortcut must leave this key press alone: it is held
 * down, part of a browser shortcut, or already handled.
 */
function isReservedPress(event: KeyboardEvent): boolean {
  return (
    event.defaultPrevented ||
    event.repeat ||
    event.ctrlKey ||
    event.metaKey ||
    event.altKey
  );
}

/**
 * True when Enter belongs to the focused control, such as Back, a link or an
 * option not yet picked. Enter on a picked option moves on, so that choosing
 * and continuing are two presses of the same key.
 */
function ownsEnter(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  const control = target.closest("button, a[href]");
  return (
    control !== null &&
    control.getAttribute("aria-pressed") !== "true" &&
    control.getAttribute("aria-checked") !== "true"
  );
}

/** The step's closing row: an optional way back, and the one way on. */
function StepActions({
  label = "Continue",
  type = "button",
  disabled = false,
  pending = false,
  onContinue,
  onBack,
}: {
  label?: string;
  type?: "button" | "submit";
  disabled?: boolean;
  pending?: boolean;
  onContinue?: () => void;
  onBack?: (() => void) | undefined;
}): ReactElement {
  return (
    <div className={s.actions}>
      {onBack && (
        <button
          type="button"
          className={s.backButton}
          disabled={pending}
          onClick={onBack}
        >
          Back
        </button>
      )}
      <ActionButton
        type={type}
        className={s.continueButton}
        disabled={disabled}
        pending={pending}
        {...(onContinue ? { onClick: onContinue } : {})}
      >
        {label}
        <span className={s.arrowNudge} aria-hidden="true">
          <ArrowRight size="1em" />
        </span>
      </ActionButton>
    </div>
  );
}

/**
 * Focuses itself on arrival so each new step is announced. It mounts with its
 * step, after the outgoing one has left, so focus cannot land on a heading
 * that is about to be removed.
 */
function StepHeading({
  takesFocus,
  hasSubtitle,
  children,
}: {
  takesFocus: boolean;
  hasSubtitle: boolean;
  children: string;
}): ReactElement {
  const heading = useRef<HTMLHeadingElement>(null);
  const focusOnArrival = useRef(takesFocus);
  useEffect(() => {
    if (!focusOnArrival.current) return;
    heading.current?.focus({ preventScroll: true });
    heading.current?.closest("section")?.scrollTo({ top: 0 });
  }, []);
  return (
    <h1
      ref={heading}
      tabIndex={-1}
      className={
        hasSubtitle ? `${entry.title} ${entry.titleWithLede}` : entry.title
      }
    >
      {children}
    </h1>
  );
}

let lastRenderedStepIndex = 0;

const STEP_TRANSITION_VARIANTS = {
  enter: (dir: number) => ({ opacity: 0, x: dir * 22 }),
  center: {
    opacity: 1,
    x: 0,
    transition: { duration: 0.22, ease: m.ease.arrive },
  },
  exit: (dir: number) => ({
    opacity: 0,
    x: dir * -18,
    transition: { duration: 0.14, ease: m.ease.arrive },
  }),
};

export function OnboardingStageShell({
  step,
  logoFlipOffset = 0,
  title,
  subtitle,
  children,
}: {
  step: OnboardingStep;
  logoFlipOffset?: number;
  title: string;
  subtitle?: string;
  children: ReactNode;
}): ReactElement {
  const animate = useAllowsControlMotion();
  const scene = useRef<HTMLElement>(null);
  const currentIdx = STEPS.indexOf(step);
  const direction = currentIdx >= lastRenderedStepIndex ? 1 : -1;

  useEffect(() => {
    lastRenderedStepIndex = currentIdx;
  }, [currentIdx]);
  useEffect(
    () => (scene.current ? followEntryKeyboard(scene.current) : undefined),
    [],
  );

  return (
    <section
      ref={scene}
      className={entry.scene}
      aria-label="Spellwake onboarding"
    >
      <div className={s.stage}>
        <div className={s.card}>
          <SpellwakeLogo
            className={s.mark}
            mode="loader"
            halfCycleStep={currentIdx + logoFlipOffset}
          />
          <ol className={s.progressRail} aria-label="Setup progress">
            {STEPS.map((id, idx) => {
              const state =
                idx < currentIdx
                  ? "done"
                  : idx === currentIdx
                    ? "active"
                    : "upcoming";
              return (
                <li
                  key={id}
                  className={s.progressSegment}
                  data-state={state}
                  aria-label={`Step ${idx + 1} of ${STEPS.length}`}
                  aria-current={state === "active" ? "step" : undefined}
                >
                  {state === "active" && (
                    <motion.span
                      layoutId="onboarding-progress-active"
                      className={s.progressActive}
                      transition={
                        animate
                          ? { type: "spring", stiffness: 360, damping: 32 }
                          : { duration: 0 }
                      }
                    />
                  )}
                </li>
              );
            })}
          </ol>

          <AnimatePresence mode="wait" initial={false} custom={direction}>
            <motion.div
              key={step}
              custom={direction}
              className={s.stepBody}
              variants={STEP_TRANSITION_VARIANTS}
              initial={animate ? "enter" : false}
              animate="center"
              {...(animate ? { exit: "exit" } : {})}
            >
              <div className={s.titleBlock}>
                {/* The username step sends focus to its field instead. */}
                <StepHeading
                  takesFocus={step !== "username"}
                  hasSubtitle={Boolean(subtitle)}
                >
                  {title}
                </StepHeading>
                {subtitle && <p className={entry.lede}>{subtitle}</p>}
              </div>
              {children}
            </motion.div>
          </AnimatePresence>
        </div>
      </div>
    </section>
  );
}

export function UsernameStepScreen({
  username,
  error,
  isCreating,
  focusField,
  onUsernameChange,
  onSubmit,
}: {
  username: string;
  error: string | null;
  isCreating: boolean;
  focusField: number;
  onUsernameChange: (value: string) => void;
  onSubmit: () => void;
}): ReactElement {
  const formRef = useRef<HTMLFormElement>(null);

  useEffect(() => {
    formRef.current?.querySelector("input")?.focus();
  }, [focusField]);

  const canSubmit = username.trim().length >= 3 && !isCreating;

  const handleSubmit = (event: FormEvent<HTMLFormElement>): void => {
    event.preventDefault();
    if (canSubmit) onSubmit();
  };

  return (
    <form
      ref={formRef}
      className={s.usernameForm}
      onSubmit={handleSubmit}
      noValidate
    >
      <div className={s.content}>
        <TextField
          label="Username"
          className={`${entry.field} ${s.narrowField}`}
          autoFocus
          value={username}
          onValueChange={onUsernameChange}
          hint="3–24 letters, numbers or underscores"
          {...(error ? { error } : {})}
          autoComplete="off"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          enterKeyHint="next"
          maxLength={24}
          disabled={isCreating}
        />
      </div>
      <StepActions type="submit" disabled={!canSubmit} pending={isCreating} />
    </form>
  );
}

export function TwoModesStepScreen({
  onContinue,
}: {
  onContinue: () => void;
}): ReactElement {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (isReservedPress(event)) return;
      if (
        event.key === "ArrowRight" ||
        (event.key === "Enter" && !ownsEnter(event.target))
      ) {
        event.preventDefault();
        onContinue();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onContinue]);

  const patreonMaskUrl = `url("${import.meta.env.BASE_URL}account/patreon.svg")`;

  return (
    <>
      <div className={s.content}>
        <div className={s.modeList}>
          <article className={s.modeRow}>
            <Globe className={s.modeGlyph} aria-hidden="true" />
            <div className={s.modeBody}>
              <h2 className={s.modeTitle}>Open Play</h2>
              <p className={s.modeCopy}>
                Play against your friends and bots with any card (both real and
                custom ones).
              </p>
            </div>
          </article>

          <article className={`${s.modeRow} ${s.modeRowDivided}`}>
            <Toolbox className={s.modeGlyph} aria-hidden="true" />
            <div className={s.modeBody}>
              <h2 className={s.modeTitle}>Collection Play</h2>
              <p className={s.modeCopy}>
                Use coins and trade to build your collection, competing against
                others along the way.
              </p>
            </div>
          </article>

          <a
            className={s.patreonLink}
            href="https://patreon.spellwake.com/join"
            target="_blank"
            rel="noopener noreferrer"
          >
            <span
              className={s.patreonGlyph}
              aria-hidden="true"
              style={{
                maskImage: patreonMaskUrl,
                WebkitMaskImage: patreonMaskUrl,
              }}
            />
            <div className={s.modeBody}>
              <h2 className={s.modeTitle}>Support on Patreon</h2>
              <p className={s.modeCopy}>
                Keep Spellwake free forever by supporting us on Patreon,
                unlocking tiered cosmetics and extra Advanced Bot matches.
              </p>
            </div>
            <span className={s.patreonExternal} aria-hidden="true">
              <ArrowUpRight size={designPixels(22)} />
            </span>
          </a>
        </div>
      </div>

      <StepActions onContinue={onContinue} />
    </>
  );
}

export function StarterDeckStepScreen({
  selected,
  isClaiming,
  onToggle,
  onBack,
  onConfirm,
}: {
  selected: readonly FoundationsHalfColor[];
  isClaiming: boolean;
  onToggle: (color: FoundationsHalfColor) => void;
  onBack: () => void;
  onConfirm: () => void;
}): ReactElement {
  const canConfirm = selected.length === 2 && !isClaiming;

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (isClaiming || isReservedPress(event)) return;
      const match = FOUNDATIONS_HALVES.find((h) => h.keyHint === event.key);
      if (match) {
        event.preventDefault();
        onToggle(match.color);
        return;
      }
      if (
        event.key === "Enter" &&
        selected.length === 2 &&
        !ownsEnter(event.target)
      ) {
        event.preventDefault();
        onConfirm();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isClaiming, onToggle, onConfirm, selected.length]);

  const selectedHalves = FOUNDATIONS_HALVES.filter((h) =>
    selected.includes(h.color),
  );
  const summaryText =
    selectedHalves.length === 2
      ? `Two ${formatMagicColorCode([selectedHalves[0]!.color, selectedHalves[1]!.color])} decks · 4,500 coins · Welcome milestones`
      : selectedHalves.length === 1
        ? `${selectedHalves[0]!.label} selected · pick your other half`
        : "Standard and Crucible decks · 4,500 coins · Welcome milestones";

  return (
    <>
      <div className={s.content}>
        <div
          className={s.halfRow}
          role="group"
          aria-label="Starter deck halves"
        >
          {FOUNDATIONS_HALVES.map((half) => {
            const isSelected = selected.includes(half.color);
            const isDimmed = selected.length === 2 && !isSelected;
            return (
              <button
                key={half.color}
                type="button"
                className={s.halfTile}
                data-selected={isSelected}
                data-dimmed={isDimmed}
                aria-pressed={isSelected}
                disabled={isClaiming}
                onClick={() => onToggle(half.color)}
              >
                {isSelected && (
                  <span className={s.checkDot} aria-hidden="true">
                    <Check size="1.05em" />
                  </span>
                )}
                <img
                  className={s.manaIcon}
                  src={manaSymbolUrl(half.manaSymbol)}
                  alt=""
                />
                <div className={s.halfMeta}>
                  <div className={s.halfName}>{half.label}</div>
                  <div className={s.halfTheme}>{half.archetype}</div>
                </div>
              </button>
            );
          })}
        </div>

        <p className={s.summaryLine} role="status">
          {summaryText}
        </p>
      </div>

      <StepActions
        disabled={!canConfirm}
        pending={isClaiming}
        onContinue={onConfirm}
        onBack={onBack}
      />
    </>
  );
}

export function ReferralStepScreen({
  selected,
  detail,
  isSaving,
  onSelect,
  onDetailChange,
  onBack,
  onSkip,
  onFinish,
}: {
  selected: OnboardingReferralSource | null;
  detail: string;
  isSaving: boolean;
  onSelect: (source: OnboardingReferralSource) => void;
  onDetailChange: (value: string) => void;
  onBack?: (() => void) | undefined;
  onSkip: () => void;
  onFinish: () => void;
}): ReactElement {
  const detailWrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (selected !== "other") return;
    const raf = requestAnimationFrame(() => {
      detailWrapRef.current?.querySelector("input")?.focus();
    });
    return () => cancelAnimationFrame(raf);
  }, [selected]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (isSaving || isReservedPress(event)) return;
      const target = event.target as HTMLElement | null;
      const isTyping =
        target?.tagName === "INPUT" || target?.tagName === "TEXTAREA";
      if (event.key === "Escape") {
        event.preventDefault();
        onSkip();
        return;
      }
      if (isTyping) {
        if (event.key === "Enter") {
          event.preventDefault();
          onFinish();
        }
        return;
      }
      const match = REFERRAL_OPTIONS.find((opt) => opt.keyHint === event.key);
      if (match) {
        event.preventDefault();
        onSelect(match.id);
        return;
      }
      if (event.key === "Enter" && !ownsEnter(event.target)) {
        event.preventDefault();
        if (selected) onFinish();
        else onSkip();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isSaving, onSelect, onSkip, onFinish, selected]);

  return (
    <>
      <div className={s.content}>
        <div
          className={s.referralWrap}
          role="radiogroup"
          aria-label="Discovery source"
        >
          {REFERRAL_OPTIONS.map((option) => {
            const isSelected = selected === option.id;
            return (
              <button
                key={option.id}
                type="button"
                role="radio"
                aria-checked={isSelected}
                className={s.referralPill}
                data-selected={isSelected}
                disabled={isSaving}
                onClick={() => onSelect(option.id)}
              >
                {option.label}
              </button>
            );
          })}
        </div>

        <AnimatePresence initial={false}>
          {selected === "other" && (
            <motion.div
              key="referral-other-detail"
              className={s.detailWrap}
              initial={{ opacity: 0, height: 0, y: -6 }}
              animate={{ opacity: 1, height: "auto", y: 0 }}
              exit={{ opacity: 0, height: 0, y: -6 }}
              transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }}
              // The field opens below the fold on short screens.
              onAnimationComplete={() =>
                detailWrapRef.current?.scrollIntoView({ block: "nearest" })
              }
            >
              <div ref={detailWrapRef} className={s.detailInner}>
                <TextField
                  label="Where did you find us?"
                  className={entry.field}
                  value={detail}
                  onValueChange={onDetailChange}
                  placeholder="Podcast, local game store..."
                  disabled={isSaving}
                />
              </div>
            </motion.div>
          )}
        </AnimatePresence>
      </div>

      <StepActions
        label="Enter Spellwake"
        pending={isSaving}
        onContinue={selected ? onFinish : onSkip}
        onBack={onBack}
      />
    </>
  );
}
