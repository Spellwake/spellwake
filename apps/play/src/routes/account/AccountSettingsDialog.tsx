import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import {
  ArrowUpRight,
  AudioLines,
  Check,
  ChevronLeft,
  ChevronRight,
  CreditCard,
  LogOut,
  Music,
  Patreon,
  ReceiptText,
  Settings,
  ShieldAlert,
  Volume2,
} from "@spellwake/ui/icons";
import { useAtom } from "jotai";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  PATREON_TIER_PALETTES,
  getUnlockedPatreonTiers,
  rankToSealId,
  resolvePortraitSealId,
  type PortraitSealId,
} from "@spellwake/rank-emblem/spec";
import {
  ActionButton,
  Dialog,
  LoadingShape,
  LoadingState,
  RangeSlider,
  SplitStageBackdrop,
} from "@spellwake/ui";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import type {
  AccountSettingsSource,
  BadgeChoice,
  Portrait as PortraitData,
} from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import { useShellLayout } from "../../lib/display-scale";
import { useDefaultPortraitArt } from "../../account/default-portrait";
import { MatchControlsPanel } from "../match/MatchControlsPanel";
import { playMatchOneShot } from "../../match/match-audio";
import {
  matchPreferences,
  readPreferences,
  type MatchPreferences,
} from "../../match/table-panels";
import { ArtworkPane } from "./ArtworkPane";
import { DangerPane } from "./DangerPane";
import { useCommand, useNotice } from "./operation";
import { PurchasesPane } from "./PurchasesPane";
import * as s from "./account-modal.css";

export const ACCOUNT_SECTIONS = [
  "profile",
  "patreon",
  "billing",
  "account",
] as const;
export type AccountSection = (typeof ACCOUNT_SECTIONS)[number];

type Ready = Extract<AccountSettingsSource, { status: "ready" }>;
type RightView = "audio" | "controls" | "overview" | "artwork" | "purchases" | "danger" | "requested";

const AUDIO_CHANNELS = [
  { key: "master", name: "Master volume", Icon: Volume2 },
  { key: "music", name: "Music", Icon: Music },
  { key: "effects", name: "Sound effects", Icon: AudioLines },
] as const;

function AudioPreferencesPane(): ReactElement {
  const [stored, store] = useAtom(matchPreferences);
  const preferences = readPreferences(stored);
  const lastPreviewAt = useRef(0);
  const change = (next: Partial<MatchPreferences>) => {
    const merged = { ...preferences, ...next };
    store(merged);
    if (next.effects !== undefined || next.master !== undefined) {
      const now = performance.now();
      if (now - lastPreviewAt.current >= 160) {
        lastPreviewAt.current = now;
        playMatchOneShot({ kind: "tap" }, (merged.master * merged.effects) / 10000);
      }
    }
  };

  return (
    <div className={s.audioGroup}>
      {AUDIO_CHANNELS.map(({ key, name, Icon }) => (
        <div key={key} className={s.staticRow}>
          <span className={s.rowLeft}>
            <span className={s.rowIcon} aria-hidden="true">
              <Icon size={20} strokeWidth={1.7} />
            </span>
            <span className={s.rowTitle}>{name}</span>
          </span>
          <span className={s.audioControl}>
            <RangeSlider
              label={name}
              value={preferences[key]}
              min={0}
              max={100}
              step={1}
              valueText={`${preferences[key]}%`}
              onValueChange={(value) => change({ [key]: value })}
            />
          </span>
        </div>
      ))}
    </div>
  );
}

type FrameOption = {
  readonly value: BadgeChoice;
  readonly label: string;
  readonly sealId: PortraitSealId;
};

/** Official Font Awesome 7.3.1 Brands Patreon mark, matching the solid icon family. */
function PatreonMark(): ReactElement {
  return (
    <span className={s.rowIcon} aria-hidden="true">
      <Patreon size={17} />
    </span>
  );
}

/** Concise one-line Patreon connection status. */
function patreonStatusText(patreon: Ready["patreon"]): string {
  const tierLabel = patreon.tier
    ? PATREON_TIER_PALETTES[patreon.tier].label
    : null;
  switch (patreon.link) {
    case "active":
      return tierLabel ? `Connected · ${tierLabel}` : "Connected";
    case "linked":
      return "Connected";
    case "inactive":
      return "Inactive";
    case "unlinked":
      return "Not linked";
    case "unknown":
      return "Unavailable";
  }
}

function DeletionRequestedPane({
  onClose,
}: {
  onClose: () => void;
}): ReactElement {
  const closeRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    closeRef.current?.focus({ preventScroll: true });
  }, []);

  return (
    <>
      <header className={s.viewHeader}>
        <h3 className={s.viewTitle}>Deletion requested</h3>
      </header>
      <div className={s.requestedCard}>
        <p className={s.bodyText}>
          Your deletion request has been received. Waiting for any active
          matches or pending orders to finish.
        </p>
      </div>
      <div className={s.subViewFooter}>
        <ActionButton
          ref={closeRef}
          className={s.footerAction}
          treatment="form"
          data-autofocus=""
          onClick={onClose}
        >
          Close
        </ActionButton>
      </div>
    </>
  );
}

/** Single-row horizontal carousel of live 3D avatar frames with quiet scroll arrows. */
function AvatarFrameCarousel({
  options,
  effectiveBadge,
  displayPortrait,
  canEditBadges,
  onSelectBadge,
}: {
  options: readonly FrameOption[];
  effectiveBadge: BadgeChoice;
  displayPortrait: PortraitData | null;
  canEditBadges: boolean;
  onSelectBadge: (next: BadgeChoice) => void;
}): ReactElement {
  const railRef = useRef<HTMLDivElement>(null);
  const [canScrollLeft, setCanScrollLeft] = useState(false);
  const [canScrollRight, setCanScrollRight] = useState(false);

  const updateScroll = useCallback((): void => {
    const rail = railRef.current;
    if (!rail) return;
    const maxScroll = rail.scrollWidth - rail.clientWidth;
    setCanScrollLeft(rail.scrollLeft > 4);
    setCanScrollRight(maxScroll - rail.scrollLeft > 4);
  }, []);

  useEffect(() => {
    const rail = railRef.current;
    if (!rail) return;
    updateScroll();
    const observer = new ResizeObserver(updateScroll);
    observer.observe(rail);
    return () => observer.disconnect();
  }, [options.length, updateScroll]);

  const scrollByStep = (direction: -1 | 1): void => {
    const rail = railRef.current;
    if (!rail) return;
    const step = Math.max(180, Math.round(rail.clientWidth * 0.72));
    rail.scrollBy({ left: direction * step, behavior: "smooth" });
  };

  const hasOverflow = canScrollLeft || canScrollRight;
  // Open on the frame in use, which may sit past the end of the rail. The
  // arrows narrow the rail when they appear, so this waits for them.
  useLayoutEffect(() => {
    const rail = railRef.current;
    const chosen = rail?.querySelector<HTMLElement>('[aria-checked="true"]');
    if (!rail || !chosen) return;
    rail.scrollLeft =
      chosen.offsetLeft - (rail.clientWidth - chosen.offsetWidth) / 2;
  }, [hasOverflow]);

  return (
    <div className={s.carouselWrap}>
      {hasOverflow && (
        <button
          type="button"
          className={s.carouselNav}
          aria-label="Previous frames"
          disabled={!canScrollLeft}
          onClick={() => scrollByStep(-1)}
        >
          <ChevronLeft
            aria-hidden="true"
            size={24}
            strokeWidth={1.8}
            className={s.carouselNavIconPrev}
          />
        </button>
      )}

      <div
        ref={railRef}
        className={s.frameCarousel}
        data-more={
          canScrollLeft && canScrollRight
            ? "both"
            : canScrollLeft
              ? "start"
              : canScrollRight
                ? "end"
                : undefined
        }
        role="radiogroup"
        aria-labelledby="account-frame-label"
        onScroll={updateScroll}
      >
        {options.map((option) => {
          const isSelected = effectiveBadge === option.value;
          return (
            <button
              key={option.value}
              type="button"
              role="radio"
              aria-checked={isSelected}
              className={s.frameOption}
              disabled={!canEditBadges}
              onClick={(event) => {
                const rail = railRef.current;
                if (rail) {
                  const button = event.currentTarget;
                  const targetLeft =
                    button.offsetLeft -
                    (rail.clientWidth - button.offsetWidth) / 2;
                  const maxLeft = Math.max(
                    0,
                    rail.scrollWidth - rail.clientWidth,
                  );
                  rail.scrollTo({
                    left: Math.max(0, Math.min(maxLeft, targetLeft)),
                    behavior: "smooth",
                  });
                }
                onSelectBadge(option.value);
              }}
            >
              <span className={s.framePreviewWrap}>
                <Portrait
                  portrait={displayPortrait}
                  sealId={option.sealId}
                  diameter={128}
                  interactive3D="preview"
                />
                {isSelected && (
                  <span className={s.frameCheck} aria-hidden="true">
                    <Check size={14} strokeWidth={2.8} />
                  </span>
                )}
              </span>
              <span className={s.frameLabel}>{option.label}</span>
            </button>
          );
        })}
      </div>

      {hasOverflow && (
        <button
          type="button"
          className={s.carouselNav}
          aria-label="More frames"
          disabled={!canScrollRight}
          onClick={() => scrollByStep(1)}
        >
          <ChevronRight
            aria-hidden="true"
            size={24}
            strokeWidth={1.8}
            className={s.carouselNavIconNext}
          />
        </button>
      )}
    </div>
  );
}

function OverviewPane({
  source,
  displayPortrait,
  effectiveBadge,
  isSavingBadge,
  onSelectBadge,
  onOpenAudio,
  onOpenControls,
  onOpenPurchases,
  onOpenDanger,
  onSignOut,
  say,
  clear,
}: {
  source: Ready;
  displayPortrait: PortraitData | null;
  effectiveBadge: BadgeChoice;
  isSavingBadge: boolean;
  onSelectBadge: (next: BadgeChoice) => void;
  onOpenAudio: () => void;
  onOpenControls: () => void;
  onOpenPurchases: () => void;
  onOpenDanger: () => void;
  onSignOut?: (() => void) | null;
  say: ReturnType<typeof useNotice>["say"];
  clear: () => void;
}): ReactElement {
  const patreonCommand = useCommand();
  const billingCommand = useCommand();

  const { patreon, billing, badges } = source;
  const { problem, dismissProblem } = patreon;
  useEffect(() => {
    if (problem === null) return;
    say(problem);
    dismissProblem();
  }, [problem, dismissProblem, say]);

  const unlockedPatreon = getUnlockedPatreonTiers(
    badges?.activePatreonTier ?? null,
  );
  const hasEarnedRank =
    badges?.highestRank !== null &&
    badges?.highestRank !== undefined &&
    badges.highestRank.tier !== "unranked";
  const rankSealId = rankToSealId(badges?.highestRank ?? null);

  const frameOptions: readonly FrameOption[] = [
    { value: "none", label: "None", sealId: DEFAULT_UNBADGED_SEAL_ID },
    ...(hasEarnedRank
      ? [{ value: "rank" as const, label: "Rank", sealId: rankSealId }]
      : []),
    ...unlockedPatreon.map((tier) => ({
      value: `patreon:${tier}` as const,
      label: PATREON_TIER_PALETTES[tier].label,
      sealId: `patreon-${tier}` as PortraitSealId,
    })),
  ];

  const canEditBadges = badges !== null && !isSavingBadge;

  const isPatreonLinked =
    patreon.link === "active" ||
    patreon.link === "inactive" ||
    patreon.link === "linked";
  const patreonAction = isPatreonLinked ? patreon.manage : patreon.connect;

  const runPatreon = (): void => {
    if (!patreonAction) return;
    say("Opening Patreon…", "working");
    void patreonCommand.run(patreonAction).then((outcome) => {
      if (outcome?.status === "fail") say(outcome.message);
      else clear();
    });
  };

  const runBilling = (): void => {
    if (!billing.manage) return;
    say("Opening Stripe billing…", "working");
    void billingCommand.run(billing.manage).then((outcome) => {
      if (outcome?.status === "fail") say(outcome.message);
      else clear();
    });
  };

  return (
    <>
      <header className={s.viewHeader}>
        <h3 className={s.viewTitle}>Account</h3>
      </header>

      <div className={s.overviewScroll}>
        <section
          className={s.frameSection}
          aria-labelledby="account-frame-label"
        >
          <h4 id="account-frame-label" className={s.sectionLabel}>
            Framing
          </h4>
          <AvatarFrameCarousel
            options={frameOptions}
            effectiveBadge={effectiveBadge}
            displayPortrait={displayPortrait}
            canEditBadges={canEditBadges}
            onSelectBadge={onSelectBadge}
          />
        </section>

        <div className={s.rowList}>
          <div className={s.staticRow}>
            <div className={s.rowLeft}>
              <PatreonMark />
              <div className={s.rowCopy}>
                <span className={s.rowTitle}>Patreon</span>
                <span className={s.rowStatus}>
                  {patreonStatusText(patreon)}
                </span>
              </div>
            </div>
            <ActionButton
              className={s.rowActionButton}
              treatment="compact-form"
              disabled={patreonAction === null}
              pending={patreonCommand.isBusy || patreon.isLinking}
              onClick={runPatreon}
            >
              {isPatreonLinked ? "Manage" : "Connect"}
            </ActionButton>
          </div>
          <div className={s.staticRow}>
            <div className={s.rowLeft}>
              <span className={s.rowIcon} aria-hidden="true">
                <CreditCard size={20} strokeWidth={1.7} />
              </span>
              <span className={s.rowTitle}>Billing</span>
            </div>
            <button
              type="button"
              className={s.linkAction}
              disabled={billing.manage === null || billingCommand.isBusy}
              aria-busy={billingCommand.isBusy || undefined}
              onClick={runBilling}
            >
              Manage billing
              <ArrowUpRight aria-hidden="true" size={16} strokeWidth={1.9} />
            </button>
          </div>
          <button
            type="button"
            className={s.interactiveRow}
            onClick={onOpenPurchases}
          >
            <span className={s.rowLeft}>
              <span className={s.rowIcon} aria-hidden="true">
                <ReceiptText size={20} strokeWidth={1.7} />
              </span>
              <span className={s.rowTitle}>Purchase history</span>
            </span>
            <ChevronRight
              aria-hidden="true"
              size={18}
              strokeWidth={1.8}
              className={s.chevronIcon}
            />
          </button>
        </div>

        <div className={s.rowList}>
          <button type="button" className={s.interactiveRow} onClick={onOpenAudio}>
            <span className={s.rowLeft}>
              <span className={s.rowIcon} aria-hidden="true">
                <Volume2 size={20} strokeWidth={1.7} />
              </span>
              <span className={s.rowTitle}>Audio</span>
            </span>
            <ChevronRight aria-hidden="true" size={18} strokeWidth={1.8} className={s.chevronIcon} />
          </button>
          <button type="button" className={s.interactiveRow} onClick={onOpenControls}>
            <span className={s.rowLeft}>
              <span className={s.rowIcon} aria-hidden="true">
                <Settings size={20} strokeWidth={1.7} />
              </span>
              <span className={s.rowTitle}>Controls</span>
            </span>
            <ChevronRight aria-hidden="true" size={18} strokeWidth={1.8} className={s.chevronIcon} />
          </button>
        </div>

        <div className={s.rowList}>
          {onSignOut && (
            <button
              type="button"
              className={s.interactiveRow}
              onClick={onSignOut}
            >
              <span className={s.rowLeft}>
                <span className={s.rowIcon} aria-hidden="true">
                  <LogOut size={20} strokeWidth={1.7} />
                </span>
                <span className={s.rowTitle}>Sign out</span>
              </span>
            </button>
          )}
          <button
            type="button"
            className={`${s.interactiveRow} ${s.dangerRow}`}
            onClick={onOpenDanger}
          >
            <span className={s.rowLeft}>
              <span
                className={`${s.rowIcon} ${s.dangerIcon}`}
                aria-hidden="true"
              >
                <ShieldAlert size={20} strokeWidth={1.7} />
              </span>
              <span className={`${s.rowTitle} ${s.dangerRowTitle}`}>
                Danger zone
              </span>
            </span>
            <ChevronRight
              aria-hidden="true"
              size={18}
              strokeWidth={1.8}
              className={s.chevronIcon}
            />
          </button>
        </div>
      </div>
    </>
  );
}

/**
 * Account modal: the player in their own chamber on the left, live 3D avatar
 * frame carousel (None, Rank, plus each unlocked Patreon tier) and in-place
 * right-pane sub-views for artwork, purchases, and danger zone. Never stacks
 * child popups.
 */
export function AccountSettingsDialog({
  source,
  section,
  onSectionChange,
  onClose,
  onSignOut,
  returnFocusRef,
}: {
  source: AccountSettingsSource;
  section: AccountSection;
  onSectionChange: (section: AccountSection) => void;
  onClose: () => void;
  onSignOut?: (() => void) | null;
  /** The control to return focus to on closing, when the opener is gone. */
  returnFocusRef?: RefObject<HTMLElement | null>;
}): ReactElement {
  const notice = useNotice();
  useToastFeedback(notice.items);
  const badgeCommand = useCommand();
  const [isAudioOpen, setIsAudioOpen] = useState(false);
  const [isControlsOpen, setIsControlsOpen] = useState(false);
  const [isArtworkOpen, setIsArtworkOpen] = useState(false);
  const [previewPortrait, setPreviewPortrait] = useState<PortraitData | null>(
    null,
  );
  const [pendingBadge, setPendingBadge] = useState<BadgeChoice | null>(null);
  const [isSubViewBusy, setIsSubViewBusy] = useState(false);

  const isCompact = useShellLayout() === "compact";
  const ready = source.status === "ready" ? source : null;
  const isDeleting = ready?.deletion.state === "requested";
  const isUnavailable =
    source.status !== "ready" && source.status !== "loading";
  const { say, clear } = notice;

  useEffect(() => {
    if (isUnavailable) say("Couldn’t load account.");
  }, [isUnavailable, say]);

  useEffect(() => {
    if (section === "billing" || section === "account" || isDeleting) {
      setIsArtworkOpen(false);
      setIsAudioOpen(false);
      setIsControlsOpen(false);
    }
  }, [section, isDeleting]);

  const activeView: RightView = isDeleting
    ? "requested"
    : isArtworkOpen && ready?.picture
      ? "artwork"
      : section === "billing"
        ? "purchases"
        : section === "account"
          ? "danger"
          : isAudioOpen
            ? "audio"
            : isControlsOpen
              ? "controls"
              : "overview";

  const hasEarnedRank =
    ready?.badges?.highestRank !== null &&
    ready?.badges?.highestRank !== undefined &&
    ready.badges.highestRank.tier !== "unranked";

  const rawBadge: BadgeChoice = pendingBadge ?? ready?.badge ?? "none";
  const effectiveBadge: BadgeChoice =
    rawBadge === "rank" && !hasEarnedRank ? "none" : rawBadge;

  const rawDisplayPortrait: PortraitData | null =
    previewPortrait ?? ready?.portrait ?? null;
  const defaultPortrait = useDefaultPortraitArt(
    !rawDisplayPortrait?.artUrl,
    ready?.username,
  );
  const displayPortrait: PortraitData | null = rawDisplayPortrait?.artUrl
    ? rawDisplayPortrait
    : defaultPortrait;

  const displaySealId: PortraitSealId = ready
    ? !hasEarnedRank && effectiveBadge === "none"
      ? DEFAULT_UNBADGED_SEAL_ID
      : pendingBadge !== null
        ? resolvePortraitSealId({
            context: "profile",
            selectedBadge: effectiveBadge,
            activePatreonTier: ready.badges?.activePatreonTier ?? null,
            highestRank: ready.badges?.highestRank ?? null,
          })
        : ready.sealId
    : DEFAULT_UNBADGED_SEAL_ID;

  const canEditPicture = Boolean(ready?.picture && !isDeleting);

  const openArtwork = useCallback((): void => {
    if (!canEditPicture) return;
    if (section !== "profile") onSectionChange("profile");
    setIsAudioOpen(false);
    setIsControlsOpen(false);
    setIsArtworkOpen(true);
  }, [canEditPicture, section, onSectionChange]);

  const closeArtwork = useCallback((): void => {
    setIsArtworkOpen(false);
    setPreviewPortrait(null);
  }, []);

  const handleSelectBadge = useCallback(
    (next: BadgeChoice): void => {
      if (!ready?.badges || next === effectiveBadge) return;
      setPendingBadge(next);
      void badgeCommand
        .run(() => ready.badges!.save(next))
        .then((outcome) => {
          setPendingBadge(null);
          if (outcome?.status === "fail") {
            say(outcome.message);
          } else {
            clear();
          }
        });
    },
    [ready, effectiveBadge, badgeCommand, say, clear],
  );

  const isDialogBusy = isSubViewBusy || badgeCommand.isBusy;

  let rightContent: ReactNode;
  if (!ready) {
    rightContent =
      source.status === "loading" ? (
        <>
          <header className={s.viewHeader}>
            <h3 className={s.viewTitle}>Account</h3>
          </header>
          <LoadingState label="Loading account">
            <div className={s.loadingStack}>
              <div className={s.loadingCircles}>
                {[0, 1].map((item) => (
                  <LoadingShape
                    key={item}
                    shape="portrait"
                    width="104px"
                    height="104px"
                  />
                ))}
              </div>
              <div className={s.loadingRows}>
                <LoadingShape width="100%" height="26px" />
                <LoadingShape width="100%" height="26px" />
                <LoadingShape width="82%" height="26px" />
              </div>
            </div>
          </LoadingState>
        </>
      ) : (
        <>
          <header className={s.viewHeader}>
            <h3 className={s.viewTitle}>Account</h3>
          </header>
          <div className={s.emptyBox}>
            <p className={s.emptySub}>Account unavailable.</p>
          </div>
        </>
      );
  } else if (activeView === "requested") {
    rightContent = <DeletionRequestedPane onClose={onClose} />;
  } else if (activeView === "artwork" && ready.picture) {
    rightContent = (
      <ArtworkPane
        picture={ready.picture}
        onPreviewChange={setPreviewPortrait}
        onBusyChange={setIsSubViewBusy}
        onDone={closeArtwork}
        onBack={closeArtwork}
        say={say}
        clear={clear}
      />
    );
  } else if (activeView === "audio") {
    rightContent = (
      <>
        <header className={s.subViewHeader}>
          <button
            type="button"
            className={s.backButton}
            aria-label="Back to account"
            onClick={() => setIsAudioOpen(false)}
          >
            <ChevronLeft aria-hidden="true" size={22} strokeWidth={1.8} />
          </button>
          <h3 className={s.subViewTitle}>Audio</h3>
        </header>
        <AudioPreferencesPane />
      </>
    );
  } else if (activeView === "controls") {
    rightContent = (
      <>
        <header className={s.subViewHeader}>
          <button
            type="button"
            className={s.backButton}
            aria-label="Back to account"
            onClick={() => setIsControlsOpen(false)}
          >
            <ChevronLeft aria-hidden="true" size={22} strokeWidth={1.8} />
          </button>
          <h3 className={s.subViewTitle}>Controls</h3>
        </header>
        <div className={s.controlsGroup}>
          <MatchControlsPanel active standalone />
        </div>
      </>
    );
  } else if (activeView === "purchases") {
    rightContent = (
      <PurchasesPane
        purchases={ready.billing.purchases}
        onBack={() => onSectionChange("profile")}
        say={say}
      />
    );
  } else if (activeView === "danger") {
    rightContent = (
      <DangerPane
        deletion={ready.deletion}
        onBusyChange={setIsSubViewBusy}
        onBack={() => onSectionChange("profile")}
        say={say}
        clear={clear}
      />
    );
  } else {
    rightContent = (
      <OverviewPane
        source={ready}
        displayPortrait={displayPortrait}
        effectiveBadge={effectiveBadge}
        isSavingBadge={badgeCommand.isBusy}
        onSelectBadge={handleSelectBadge}
        onOpenAudio={() => {
          setIsControlsOpen(false);
          setIsAudioOpen(true);
        }}
        onOpenControls={() => {
          setIsAudioOpen(false);
          setIsControlsOpen(true);
        }}
        onOpenPurchases={() => {
          setIsArtworkOpen(false);
          onSectionChange("billing");
        }}
        onOpenDanger={() => {
          setIsArtworkOpen(false);
          onSectionChange("account");
        }}
        onSignOut={onSignOut ?? null}
        say={say}
        clear={clear}
      />
    );
  }

  return (
    <Dialog
      open
      title="Account"
      chrome="bare"
      size="wide"
      className={`${s.modalShell} ${s.splitShell}`}
      busy={isDialogBusy}
      onClose={onClose}
      {...(returnFocusRef ? { returnFocusRef } : {})}
    >
      <div className={s.splitRoot} data-account-settings={activeView}>
        <aside className={s.heroPane} aria-label="Player card">
          <SplitStageBackdrop artUrl={displayPortrait?.artUrl ?? null} />
          <span className={s.heroGlow} aria-hidden="true" />

          <div className={s.heroContent}>
            {ready ? (
              <>
                <div className={s.heroPortraitSlot}>
                  <Portrait
                    portrait={displayPortrait}
                    sealId={displaySealId}
                    diameter={isCompact ? 136 : 272}
                    interactive3D
                    label="Your profile frame"
                  />
                </div>
                <div className={s.heroIdentity}>
                  <h2 className={s.heroUsername}>{ready.username}</h2>
                  {ready.tradeRestricted && (
                    <p className={s.heroDetail}>
                      Trade restricted · New account
                    </p>
                  )}
                </div>
                {!isDeleting && (
                  <div className={s.heroActionSlot}>
                    {activeView !== "artwork" && (
                      <ActionButton
                        className={s.heroAction}
                        treatment="form"
                        disabled={!canEditPicture}
                        onClick={openArtwork}
                      >
                        Change artwork
                      </ActionButton>
                    )}
                  </div>
                )}
              </>
            ) : source.status === "loading" ? (
              <div className={s.heroLoading}>
                <LoadingShape shape="portrait" width="180px" height="180px" />
                <LoadingShape width="150px" height="28px" />
              </div>
            ) : (
              <div className={s.heroLoading}>
                <Portrait
                  portrait={null}
                  sealId={DEFAULT_UNBADGED_SEAL_ID}
                  diameter={200}
                />
              </div>
            )}
          </div>
        </aside>

        <section className={s.rightPane} aria-label="Account settings">
          <div key={`${activeView}:${source.status}`} className={s.paneMotion}>
            {rightContent}
          </div>
        </section>
      </div>
    </Dialog>
  );
}
