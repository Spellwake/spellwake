import {
  useEffect,
  useRef,
  type FormEvent,
  type ReactElement,
  type ReactNode,
} from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  Layers,
  MagicCard,
  ShieldCheck,
  Sparkles,
  Trophy,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  TextField,
  useAllowsControlMotion,
} from "@spellwake/ui";
import type {
  FoundationsHalfColor,
  OnboardingReferralSource,
} from "@spellwake/application-contracts";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { motionLanguage as m } from "../../lib/motion";
import {
  FOUNDATIONS_HALVES,
  REFERRAL_OPTIONS,
} from "../../play/foundations-starters";
import * as s from "./onboarding.css";

export type OnboardingStep = "username" | "modes" | "starter" | "referral";

const STEPS: readonly { id: OnboardingStep; label: string }[] = [
  { id: "username", label: "Username" },
  { id: "modes", label: "Modes" },
  { id: "starter", label: "Starter deck" },
  { id: "referral", label: "Discovery" },
];

const asset = (path: string): string => `${import.meta.env.BASE_URL}${path}`;

function OnboardingFrame({
  step,
  title,
  subtitle,
  children,
  footerHint,
  footerActions,
}: {
  step: OnboardingStep;
  title: string;
  subtitle: string;
  children: ReactNode;
  footerHint?: ReactNode;
  footerActions: ReactNode;
}): ReactElement {
  const animate = useAllowsControlMotion();
  const headingRef = useRef<HTMLHeadingElement>(null);
  const currentIdx = STEPS.findIndex((item) => item.id === step);

  useEffect(() => {
    if (step !== "username") headingRef.current?.focus();
  }, [step]);

  return (
    <section className={s.scene} aria-label="Spellwake onboarding">
      <div className={s.stage}>
        <header className={s.header}>
          <div className={s.brand}>
            <img className={s.mark} src={asset("logo.svg")} alt="" />
            <span className={s.brandTitle}>Spellwake</span>
          </div>

          <ol className={s.stepRail} aria-label="Setup steps">
            {STEPS.map((item, idx) => {
              const state =
                idx < currentIdx
                  ? "done"
                  : idx === currentIdx
                    ? "active"
                    : "upcoming";
              return (
                <li
                  key={item.id}
                  className={s.stepPill}
                  data-state={state}
                  aria-current={state === "active" ? "step" : undefined}
                >
                  {state === "done" ? (
                    <Check aria-hidden="true" />
                  ) : (
                    <span className={s.stepIndex}>{idx + 1}</span>
                  )}
                  <span>{item.label}</span>
                </li>
              );
            })}
          </ol>
        </header>

        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            key={step}
            className={s.body}
            initial={animate ? { opacity: 0, y: 8 } : false}
            animate={{ opacity: 1, y: 0 }}
            {...(animate ? { exit: { opacity: 0, y: -6 } } : {})}
            transition={{ duration: 0.2, ease: m.ease.arrive }}
          >
            <div className={s.titleBlock}>
              <h1 ref={headingRef} tabIndex={-1} className={s.title}>
                {title}
              </h1>
              <p className={s.subtitle}>{subtitle}</p>
            </div>
            {children}
          </motion.div>
        </AnimatePresence>

        <footer className={s.footer}>
          <div className={s.kbdHint}>{footerHint}</div>
          <div className={s.footerActions}>{footerActions}</div>
        </footer>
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
  const inputWrap = useRef<HTMLFormElement>(null);

  useEffect(() => {
    inputWrap.current?.querySelector("input")?.focus();
  }, [focusField]);

  const handleSubmit = (event: FormEvent<HTMLFormElement>): void => {
    event.preventDefault();
    onSubmit();
  };

  return (
    <OnboardingFrame
      step="username"
      title="Choose your username"
      subtitle="Shown to opponents across Open Play, Collection Play, and League."
      footerHint={
        <>
          <span className={s.keyCap}>Enter</span>
          <span>Continue</span>
        </>
      }
      footerActions={
        <ActionButton
          type="submit"
          form="onboarding-username-form"
          treatment="compact-form"
          pending={isCreating}
          disabled={isCreating}
          icon={<ArrowRight />}
        >
          Continue
        </ActionButton>
      }
    >
      <form
        id="onboarding-username-form"
        ref={inputWrap}
        className={s.formRow}
        onSubmit={handleSubmit}
        noValidate
      >
        <TextField
          label="Username"
          value={username}
          onValueChange={onUsernameChange}
          {...(error ? { error } : {})}
          placeholder="planeswalker"
          autoComplete="username"
          disabled={isCreating}
        />
      </form>
    </OnboardingFrame>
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

  return (
    <OnboardingFrame
      step="modes"
      title="Two ways to play Spellwake"
      subtitle="Switch freely anytime. Neither mode costs a dime."
      footerHint={
        <>
          <span className={s.keyCap}>Enter</span>
          <span>Choose your starter deck</span>
        </>
      }
      footerActions={
        <ActionButton
          treatment="compact-form"
          icon={<ArrowRight />}
          onClick={onContinue}
        >
          Pick starter deck
        </ActionButton>
      }
    >
      <div className={s.modeGrid}>
        <article className={s.modeCard}>
          <div className={s.modeHeader}>
            <div className={s.modeTitleWrap}>
              <span className={s.modeIcon} aria-hidden="true">
                <Sparkles />
              </span>
              <h2 className={s.modeTitle}>Open Play</h2>
            </div>
            <span className={s.freeBadge}>Free</span>
          </div>
          <ul className={s.modeBullets}>
            <li className={s.modeBullet}>
              <MagicCard className={s.bulletIcon} aria-hidden="true" />
              <span>Play with every supported card in Magic right away.</span>
            </li>
            <li className={s.modeBullet}>
              <Layers className={s.bulletIcon} aria-hidden="true" />
              <span>Design and test your own custom cards in the studio.</span>
            </li>
            <li className={s.modeBullet}>
              <Check className={s.bulletIcon} aria-hidden="true" />
              <span>Host friend lobbies, cubes, or bot tables freely.</span>
            </li>
          </ul>
        </article>

        <article className={s.modeCard} data-accent="gold">
          <div className={s.modeHeader}>
            <div className={s.modeTitleWrap}>
              <span className={s.modeIcon} aria-hidden="true">
                <Trophy />
              </span>
              <h2 className={s.modeTitle}>Collection Play</h2>
            </div>
            <span className={s.freeBadge}>100% Free</span>
          </div>
          <ul className={s.modeBullets}>
            <li className={s.modeBullet}>
              <ShieldCheck className={s.bulletIcon} aria-hidden="true" />
              <span>Zero pay-to-win. Coins and cards are never sold for cash.</span>
            </li>
            <li className={s.modeBullet}>
              <Sparkles className={s.bulletIcon} aria-hidden="true" />
              <span>Earn coins through games, daily quests, and milestones.</span>
            </li>
            <li className={s.modeBullet}>
              <Layers className={s.bulletIcon} aria-hidden="true" />
              <span>Crack packs, trade on the market, and climb ranked.</span>
            </li>
          </ul>
        </article>
      </div>
    </OnboardingFrame>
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
  const deckPreviewName =
    selectedHalves.length === 2
      ? `${selectedHalves[0]!.label} & ${selectedHalves[1]!.label} Foundations`
      : selectedHalves.length === 1
        ? `${selectedHalves[0]!.label} + pick 1 more half`
        : "Select 2 monocolor halves";

  return (
    <OnboardingFrame
      step="starter"
      title="Build your Foundations starter deck"
      subtitle="Pick two 30-card halves for Collection Play. Cards enter your real collection."
      footerHint={
        <>
          <span className={s.keyCap}>1–5</span>
          <span>Toggle halves</span>
          <span className={s.keyCap}>Enter</span>
          <span>Claim deck</span>
        </>
      }
      footerActions={
        <>
          <ActionButton
            treatment="toolbar"
            icon={<ArrowLeft />}
            disabled={isClaiming}
            onClick={onBack}
          >
            Back
          </ActionButton>
          <ActionButton
            treatment="compact-form"
            pending={isClaiming}
            disabled={!canConfirm}
            icon={<ArrowRight />}
            onClick={onConfirm}
          >
            Claim starter deck
          </ActionButton>
        </>
      }
    >
      <div className={s.halfGrid} role="group" aria-label="Foundations half-decks">
        {FOUNDATIONS_HALVES.map((half) => {
          const isSelected = selected.includes(half.color);
          const isDimmed = selected.length === 2 && !isSelected;
          return (
            <button
              key={half.color}
              type="button"
              className={s.halfCard}
              data-selected={isSelected}
              data-dimmed={isDimmed}
              aria-pressed={isSelected}
              disabled={isClaiming}
              onClick={() => onToggle(half.color)}
            >
              <div className={s.halfTop}>
                <span className={s.manaOrb}>
                  <img
                    className={s.manaIcon}
                    src={manaSymbolUrl(half.manaSymbol)}
                    alt=""
                  />
                </span>
                {isSelected ? (
                  <span className={s.selectedBadge} aria-hidden="true">
                    <Check />
                  </span>
                ) : (
                  <span className={s.keyCap} aria-hidden="true">
                    {half.keyHint}
                  </span>
                )}
              </div>

              <div>
                <div className={s.halfName}>{half.label}</div>
                <div className={s.halfArchetype}>{half.archetype}</div>
              </div>

              <ul className={s.cardPreviewList}>
                {half.signatureCards.map((cardName) => (
                  <li key={cardName} className={s.cardPreviewItem} title={cardName}>
                    {cardName}
                  </li>
                ))}
              </ul>
            </button>
          );
        })}
      </div>

      <div className={s.deckSummaryBar}>
        <div className={s.summaryLeft}>
          <Layers aria-hidden="true" />
          <span>{deckPreviewName}</span>
        </div>
        <span className={s.summaryMeta}>
          60-card Standard · 34 FDN cards + 26 basic lands · +4,500 coins · 3 starter quests
        </span>
      </div>
    </OnboardingFrame>
  );
}

export function ReferralStepScreen({
  selected,
  detail,
  isSaving,
  onSelect,
  onDetailChange,
  onSkip,
  onFinish,
}: {
  selected: OnboardingReferralSource | null;
  detail: string;
  isSaving: boolean;
  onSelect: (source: OnboardingReferralSource) => void;
  onDetailChange: (value: string) => void;
  onSkip: () => void;
  onFinish: () => void;
}): ReactElement {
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
    <OnboardingFrame
      step="referral"
      title="How did you hear about Spellwake?"
      subtitle="Optional. Helps us know where players find the table."
      footerHint={
        <>
          <span className={s.keyCap}>1–7</span>
          <span>Pick</span>
          <span className={s.keyCap}>Esc</span>
          <span>Skip</span>
        </>
      }
      footerActions={
        <>
          <ActionButton
            treatment="toolbar"
            disabled={isSaving}
            onClick={onSkip}
          >
            Skip
          </ActionButton>
          <ActionButton
            treatment="compact-form"
            pending={isSaving}
            disabled={isSaving}
            icon={<ArrowRight />}
            onClick={selected ? onFinish : onSkip}
          >
            Enter Spellwake
          </ActionButton>
        </>
      }
    >
      <div className={s.referralGrid} role="radiogroup" aria-label="Discovery source">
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
              <span>{option.label}</span>
              <span className={s.keyCap} aria-hidden="true">
                {option.keyHint}
              </span>
            </button>
          );
        })}
      </div>

      {selected === "other" && (
        <div className={s.detailRow}>
          <TextField
            label="Where did you find us? (optional)"
            value={detail}
            onValueChange={onDetailChange}
            placeholder="Podcast, local game store, blog..."
            disabled={isSaving}
          />
        </div>
      )}
    </OnboardingFrame>
  );
}
