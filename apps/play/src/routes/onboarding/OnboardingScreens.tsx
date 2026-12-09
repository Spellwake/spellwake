import {
  useEffect,
  useRef,
  type FormEvent,
  type PointerEvent,
  type ReactElement,
  type ReactNode,
} from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowRight,
  ArrowUpRight,
  Check,
  Globe,
  LoaderCircle,
  Toolbox,
} from "@spellwake/ui/icons";
import { TextField, useAllowsControlMotion } from "@spellwake/ui";
import {
  foundationsStarterDeckName,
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
import * as s from "./onboarding.css";

export type OnboardingStep = "username" | "modes" | "starter" | "referral";

const STEPS: readonly OnboardingStep[] = [
  "username",
  "modes",
  "starter",
  "referral",
];

/** Tracks pointer coordinates for the radial gold sheen on primary buttons. */
function trackButtonLight(event: PointerEvent<HTMLElement>): void {
  const el = event.currentTarget;
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return;
  const x = ((event.clientX - rect.left) / rect.width) * 100;
  const y = ((event.clientY - rect.top) / rect.height) * 100;
  el.style.setProperty("--spot-x", `${x.toFixed(1)}%`);
  el.style.setProperty("--spot-y", `${y.toFixed(1)}%`);
}

function GoldContinueButton({
  label,
  type = "button",
  disabled = false,
  pending = false,
  onClick,
}: {
  label: string;
  type?: "button" | "submit";
  disabled?: boolean;
  pending?: boolean;
  onClick?: () => void;
}): ReactElement {
  return (
    <button
      type={type}
      className={s.goldPill}
      disabled={disabled || pending}
      aria-busy={pending || undefined}
      onPointerMove={trackButtonLight}
      onClick={onClick}
    >
      {pending ? (
        <LoaderCircle className={s.spinner} aria-label="Loading" />
      ) : (
        <>
          <span>{label}</span>
          <span className={s.arrowNudge} aria-hidden="true">
            <ArrowRight size={15} />
          </span>
        </>
      )}
    </button>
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
  const headingRef = useRef<HTMLHeadingElement>(null);
  const currentIdx = STEPS.indexOf(step);
  const direction = currentIdx >= lastRenderedStepIndex ? 1 : -1;

  useEffect(() => {
    lastRenderedStepIndex = currentIdx;
    if (step !== "username") headingRef.current?.focus();
  }, [step, currentIdx]);

  return (
    <section className={s.scene} aria-label="Spellwake onboarding">
      <div className={s.stage}>
        <div className={s.topChrome}>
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
                  aria-current={state === "active" ? "step" : undefined}
                >
                  {state === "active" && (
                    <motion.span
                      layoutId="onboarding-progress-active"
                      className={s.progressActiveGlow}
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
        </div>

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
              <h1 ref={headingRef} tabIndex={-1} className={s.title}>
                {title}
              </h1>
              {subtitle && <p className={s.subtitle}>{subtitle}</p>}
            </div>
            {children}
          </motion.div>
        </AnimatePresence>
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
        <div className={s.usernameField}>
          <TextField
            label="Username"
            hideLabel
            autoFocus
            value={username}
            onValueChange={onUsernameChange}
            {...(error ? { error } : {})}
            placeholder="Planeswalker"
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            maxLength={24}
            disabled={isCreating}
          />
        </div>

        <div className={s.actionColumn}>
          <GoldContinueButton
            type="submit"
            label="Continue"
            disabled={!canSubmit}
            pending={isCreating}
          />
        </div>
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
      if (event.key === "Enter" || event.key === "ArrowRight") {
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
      <div className={s.modeGrid}>
        <article className={s.modeTile} data-accent="gold">
          <Globe className={s.modeGlyph} aria-hidden="true" />
          <h2 className={s.modeTitle}>Open Play</h2>
          <p className={s.modeCopy}>
            Play against your friends and bots with any card (both real and
            custom ones).
          </p>
        </article>

        <article className={s.modeTile} data-accent="gold">
          <Toolbox className={s.modeGlyph} aria-hidden="true" />
          <h2 className={s.modeTitle}>Collection Play</h2>
          <p className={s.modeCopy}>
            Use coins and trade to build your collection, competing against
            others along the way.
          </p>
        </article>

        <a
          className={s.modeBottomTile}
          href="https://www.patreon.com/spellwake"
          target="_blank"
          rel="noopener noreferrer"
          onPointerMove={trackButtonLight}
        >
          <span
            className={s.patreonGlyph}
            aria-hidden="true"
            style={{
              maskImage: patreonMaskUrl,
              WebkitMaskImage: patreonMaskUrl,
            }}
          />
          <div className={s.modeBottomBody}>
            <h2 className={s.modeBottomTitle}>Support on Patreon</h2>
            <p className={s.modeBottomCopy}>
              Keep Spellwake running 100% completely free forever by supporting
              us on Patreon. Unlocking tiered cosmetics and additional advanced
              bot games.
            </p>
          </div>
          <span className={s.patreonExternal} aria-hidden="true">
            <ArrowUpRight size={18} />
          </span>
        </a>
      </div>

      <div className={s.actionColumn}>
        <GoldContinueButton label="Continue" onClick={onContinue} />
      </div>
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
      if (isClaiming) return;
      const match = FOUNDATIONS_HALVES.find((h) => h.keyHint === event.key);
      if (match) {
        event.preventDefault();
        onToggle(match.color);
        return;
      }
      if (event.key === "Enter" && selected.length === 2) {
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
      ? `${foundationsStarterDeckName(selectedHalves[0]!.color, selectedHalves[1]!.color)} · 4,500 coins · Welcome milestones`
      : selectedHalves.length === 1
        ? `${selectedHalves[0]!.label} selected · pick your other half`
        : "60-card Standard deck · 4,500 coins · Welcome milestones";

  return (
    <>
      <div
        className={s.halfRow}
        role="group"
        aria-label="Foundations starter halves"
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
                  <Check size={11} />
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

      <p className={s.summaryLine}>{summaryText}</p>

      <div className={s.actionColumn}>
        <GoldContinueButton
          label="Continue"
          disabled={!canConfirm}
          pending={isClaiming}
          onClick={onConfirm}
        />
        <button
          type="button"
          className={s.subtleLink}
          disabled={isClaiming}
          onClick={onBack}
        >
          Back
        </button>
      </div>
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
      if (isSaving) return;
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
      if (event.key === "Enter") {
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
          >
            <div ref={detailWrapRef} className={s.detailInner}>
              <TextField
                label="Other source"
                hideLabel
                value={detail}
                onValueChange={onDetailChange}
                placeholder="Podcast, local game store..."
                disabled={isSaving}
              />
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      <div className={s.actionColumn}>
        <GoldContinueButton
          label="Enter Spellwake"
          pending={isSaving}
          onClick={selected ? onFinish : onSkip}
        />
        {onBack && (
          <button
            type="button"
            className={s.subtleLink}
            disabled={isSaving}
            onClick={onBack}
          >
            Back
          </button>
        )}
      </div>
    </>
  );
}
