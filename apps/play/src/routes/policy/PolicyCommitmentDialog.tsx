import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
  type RefObject,
} from "react";
import { Link, useNavigate } from "react-router-dom";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { ArrowLeft } from "@spellwake/ui/icons";
import { Dialog } from "@spellwake/ui";
import { motionLanguage as m } from "../../lib/motion";
import * as s from "./policy.css";

export const POLICY_SECTIONS = ["agreement", "privacy", "terms"] as const;
export type PolicySection = (typeof POLICY_SECTIONS)[number];

const SECTION_LABEL: Record<PolicySection, string> = {
  agreement: "Community agreement",
  privacy: "Privacy policy",
  terms: "Terms & conditions",
};

type OutlineEntry = {
  readonly id: string;
  readonly label: string;
};

const OUTLINE_ENTRIES: Record<PolicySection, readonly OutlineEntry[]> = {
  agreement: [
    { id: "agreement-summary", label: "At a glance" },
    { id: "promise-why", label: "Why we're different" },
    { id: "promise-free", label: "Two ways to play" },
    { id: "promise-money", label: "Real money never buys play" },
    { id: "promise-support", label: "Kept running honestly" },
    { id: "promise-open", label: "Built for the community" },
  ],
  privacy: [
    { id: "privacy-summary", label: "At a glance" },
    { id: "privacy-collect", label: "What we collect" },
    { id: "privacy-use", label: "How we use it" },
    { id: "privacy-providers", label: "Services we rely on" },
    { id: "privacy-deletion", label: "Retention & deletion" },
    { id: "privacy-choices", label: "Your choices & age" },
    { id: "privacy-fan-content", label: "Fan Content notice" },
  ],
  terms: [
    { id: "terms-summary", label: "At a glance" },
    { id: "terms-account", label: "Your account" },
    { id: "terms-virtual", label: "Virtual items & coins" },
    { id: "terms-purchases", label: "Cosmetics & supporters" },
    { id: "terms-conduct", label: "Conduct, bans & appeals" },
    { id: "terms-liability", label: "Availability & liability" },
    { id: "notice-wizards", label: "Wizards of the Coast" },
    { id: "notice-scryfall", label: "Third-party data" },
  ],
};

const FAN_CONTENT_POLICY =
  "https://company.wizards.com/en/legal/fancontentpolicy";
const SCRYFALL = "https://scryfall.com";
const MTGJSON = "https://mtgjson.com";
const asset = (path: string): string => `${import.meta.env.BASE_URL}${path}`;

/** A link whose address is its text, so it reads the same where it cannot open. */
function Address({ href }: { href: string }): ReactElement {
  return (
    <a className={s.link} href={href} target="_blank" rel="noreferrer">
      {href.replace(/^https:\/\//, "")}
    </a>
  );
}

/** Quiet 3-bullet plain-English overview pinned at the top of each document. */
function SummaryBox({
  id,
  points,
}: {
  id: string;
  points: readonly string[];
}): ReactElement {
  return (
    <section
      id={id}
      className={s.summaryCard}
      aria-labelledby={`${id}-heading`}
    >
      <h4 id={`${id}-heading`} className={s.summaryHeading}>
        At a glance
      </h4>
      <ul className={s.summaryList}>
        {points.map((point) => (
          <li key={point} className={s.summaryItem}>
            {point}
          </li>
        ))}
      </ul>
    </section>
  );
}

function MaterialCommitment(): ReactElement {
  return (
    <>
      <p className={s.body}>
        We only sell or limit access to material when we have the right to do
        so. That can include our own work, work we commission or license, and
        products we make with public-domain material.
      </p>
      <p className={s.body}>
        We never directly or indirectly sell Magic cards, Magic artwork, or
        other Wizards of the Coast content. We also never put that content
        behind a paywall. That promise is core to what Spellwake stands for.
      </p>
    </>
  );
}

function CommunityAgreement(): ReactElement {
  return (
    <>
      <h3 className={s.docHeading}>Community agreement</h3>
      <p className={s.lead}>
        Spellwake exists so that anyone can play Magic, and to bring back the
        heart and soul of the game, without your wallet deciding what you get to
        play.
      </p>
      <SummaryBox
        id="agreement-summary"
        points={[
          "Free to play: Open Play and Collection Play are always free.",
          "Real money never buys play: coins, cards, packs, and better odds are never sold.",
          "Kept honest: ad-free, no data selling, funded by optional cosmetics and supporters.",
        ]}
      />
      <section id="promise-why" className={s.part} aria-labelledby="promise-why-h">
        <h4 id="promise-why-h" className={s.partHeading}>
          Why we’re doing this differently
        </h4>
        <p className={s.body}>
          Magic is the greatest game ever made, but for a lot of people around
          the world it has become wildly unaffordable. In paper, players turn to
          proxies just to keep sitting at the table. Online, digital Magic has
          become a cash grab where you keep paying for cards you don’t even own.
        </p>
        <p className={s.body}>
          It doesn’t have to be that way. The cards are already lovingly
          created, and having a place to play them together shouldn’t come with
          a price tag. Let’s do something different.
        </p>
      </section>
      <section
        id="promise-free"
        className={s.part}
        aria-labelledby="promise-free-h"
      >
        <h4 id="promise-free-h" className={s.partHeading}>
          Two ways to play, both free
        </h4>
        <p className={s.body}>
          Open Play lets you build and play with any supported Magic card
          against friends or AI bots. Collection Play keeps the heart and soul
          of a trading card game intact, bringing back trading to the first TCG:
          earn coins through play, open packs from a shared finite supply, and
          trade with other players with no way to buy your way ahead.
        </p>
      </section>
      <section
        id="promise-money"
        className={s.part}
        aria-labelledby="promise-money-h"
      >
        <h4 id="promise-money-h" className={s.partHeading}>
          Real money never buys play
        </h4>
        <ul className={s.promises}>
          <li className={s.promise}>
            Coins are never sold, directly or indirectly.
          </li>
          <li className={s.promise}>
            Cards and packs are never sold for real money, and neither are
            better odds or faster collecting.
          </li>
          <li className={s.promise}>
            Paid cosmetics change how things look, never how they play.
          </li>
          <li className={s.promise}>
            Predictions stake and pay in-game coins. There’s no real money and
            no cash-out.
          </li>
        </ul>
      </section>
      <section
        id="promise-support"
        className={s.part}
        aria-labelledby="promise-support-h"
      >
        <h4 id="promise-support-h" className={s.partHeading}>
          Kept running honestly
        </h4>
        <p className={s.body}>
          Every account is ad-free, and we never sell your data. We’d love for
          Spellwake to be sustainable enough to build full-time, and we want to
          earn that honestly: through generous community supporters and optional
          cosmetics for the people who enjoy them.
        </p>
        <MaterialCommitment />
      </section>
      <section
        id="promise-open"
        className={s.part}
        aria-labelledby="promise-open-h"
      >
        <h4 id="promise-open-h" className={s.partHeading}>
          Built for the community, yours to carry on
        </h4>
        <p className={s.body}>
          We’re committed to making Spellwake’s core software open source under
          the MIT license. Spellwake is for the Magic community — if we ever
          lose our way or break your trust, you should be able to take it, build
          something better, and keep these principles alive.
        </p>
      </section>
    </>
  );
}

function PrivacyPolicy(): ReactElement {
  return (
    <>
      <h3 className={s.docHeading}>Privacy policy</h3>
      <p className={s.lead}>
        We collect only what it takes to run Spellwake, keep accounts safe, and
        honor your cosmetics and supporter perks. There are no ads, no ad
        trackers, and we never sell your personal information.
      </p>
      <SummaryBox
        id="privacy-summary"
        points={[
          "Minimal data: only what is needed to run your account, matches, and perks.",
          "Zero ads or trackers: no ad networks, no marketing spam, and we never sell data.",
          "Your control: manage cosmetic defaults, unlink Patreon, or delete your account anytime.",
        ]}
      />
      <section
        id="privacy-collect"
        className={s.part}
        aria-labelledby="privacy-collect-h"
      >
        <h4 id="privacy-collect-h" className={s.partHeading}>
          What we collect
        </h4>
        <ul className={s.promises}>
          <li className={s.promise}>
            <span className={s.itemTitle}>Account and sign-in:</span> Your
            chosen username and the sign-in method you pick (email one-time
            code, Google, Apple, or Discord). Spellwake is passwordless and
            never stores a password for your account.
          </li>
          <li className={s.promise}>
            <span className={s.itemTitle}>Gameplay and preferences:</span> Your
            decks, Collection Play inventory, coin balances, match history,
            trades, predictions, friends, blocks, direct messages and cosmetic
            defaults.
          </li>
          <li className={s.promise}>
            <span className={s.itemTitle}>
              Purchases and supporter links (optional):
            </span>{" "}
            Stripe or Ko-fi handles checkout. Spellwake never receives your
            card number. We keep order and ownership records to grant or
            reverse items. For Ko-fi orders, we use your checkout email to
            match your account or send you a claim link. If you link Patreon, we
            store only minimal membership and entitlement identifiers to apply
            your frame, cosmetics and AI bot allowance, never your Patreon name
            or email.
          </li>
          <li className={s.promise}>
            <span className={s.itemTitle}>Technical and security logs:</span>{" "}
            Basic session, error and server logs needed to reconnect matches,
            fix bugs and stop abuse.
          </li>
        </ul>
      </section>
      <section
        id="privacy-use"
        className={s.part}
        aria-labelledby="privacy-use-h"
      >
        <h4 id="privacy-use-h" className={s.partHeading}>
          How we use it
        </h4>
        <p className={s.body}>
          We use this information to run Open Play, Collection Play, trading,
          messaging and hosted AI bot games, verify your sign-in, protect fair
          play and deliver cosmetics or supporter perks. We send only essential
          account messages such as one-time sign-in codes or service notices,
          never marketing spam.
        </p>
      </section>
      <section
        id="privacy-providers"
        className={s.part}
        aria-labelledby="privacy-providers-h"
      >
        <h4 id="privacy-providers-h" className={s.partHeading}>
          Services we rely on
        </h4>
        <ul className={s.promises}>
          <li className={s.promise}>
            <span className={s.itemTitle}>
              Authentication, database and hosting:
            </span>{" "}
            Supabase and our hosting infrastructure store and process account
            and game data on our behalf.
          </li>
          <li className={s.promise}>
            <span className={s.itemTitle}>Payments and memberships:</span>{" "}
            Stripe or Ko-fi handles cosmetic checkout, and Patreon manages supporter
            memberships and Discord supporter roles.
          </li>
          <li className={s.promise}>
            <span className={s.itemTitle}>Bot protection:</span> Cloudflare
            Turnstile verifies sign-in and sign-up requests to block automated
            account farms without ad tracking.
          </li>
          <li className={s.promise}>
            <span className={s.itemTitle}>Card data:</span> Card imagery and
            game metadata are sourced from Scryfall.
          </li>
        </ul>
      </section>
      <section
        id="privacy-deletion"
        className={s.part}
        aria-labelledby="privacy-deletion-h"
      >
        <h4 id="privacy-deletion-h" className={s.partHeading}>
          Retention and account deletion
        </h4>
        <p className={s.body}>
          You can request account deletion from Account settings at any time.
          Pending trades, open listings and unfilled orders are canceled, active
          commitments finish settling, and your profile, login credentials and
          local app data are removed. Minimal anonymized or financial records
          (such as completed match records affecting other players, reserved
          usernames and payment or refund references) may be retained as needed
          for game integrity, refund reconciliation and legal obligations.
        </p>
      </section>
      <section
        id="privacy-choices"
        className={s.part}
        aria-labelledby="privacy-choices-h"
      >
        <h4 id="privacy-choices-h" className={s.partHeading}>
          Your choices and age minimum
        </h4>
        <p className={s.body}>
          You can manage cosmetic defaults, unlink Patreon, or delete your
          account directly in Spellwake. Spellwake is not directed to children
          under 13 (or the minimum digital-consent age where you live), and we
          remove underage accounts created without required consent.
        </p>
      </section>
      <section
        id="privacy-fan-content"
        className={s.part}
        aria-labelledby="privacy-fan-content-h"
      >
        <h4 id="privacy-fan-content-h" className={s.partHeading}>
          Fan Content notice
        </h4>
        {/* Wording required by Wizards’ Fan Content Policy. Keep it exact. */}
        <p className={s.quoted}>
          Spellwake is unofficial Fan Content permitted under the Fan Content
          Policy. Not approved/endorsed by Wizards. Portions of the materials
          used are property of Wizards of the Coast. ©Wizards of the Coast LLC.
        </p>
        <Address href={FAN_CONTENT_POLICY} />
      </section>
    </>
  );
}

function TermsAndConditions(): ReactElement {
  return (
    <>
      <h3 className={s.docHeading}>Terms &amp; conditions</h3>
      <p className={s.lead}>
        By creating an account or using Spellwake, you agree to play fairly,
        respect other players and follow these terms.
      </p>
      <SummaryBox
        id="terms-summary"
        points={[
          "Play fairly: age 13+, one honest account, and no bots, exploits, or collusion.",
          "Virtual items only: coins, cards, packs, and stakes have no real-world cash value.",
          "Independent fan project: unofficial Wizards Fan Content on Spellwake's own engine.",
        ]}
      />
      <section
        id="terms-account"
        className={s.part}
        aria-labelledby="terms-account-h"
      >
        <h4 id="terms-account-h" className={s.partHeading}>
          Your account
        </h4>
        <ul className={s.promises}>
          <li className={s.promise}>
            You must meet the minimum age required to use online services where
            you live (at least 13).
          </li>
          <li className={s.promise}>
            Keep your sign-in method secure and pick a username that is not
            abusive, misleading or impersonating someone else.
          </li>
          <li className={s.promise}>
            Do not use automated bots, exploit bugs or run multiple accounts to
            manipulate Collection Play, trading, markets or AI bot allowances.
          </li>
        </ul>
      </section>
      <section
        id="terms-virtual"
        className={s.part}
        aria-labelledby="terms-virtual-h"
      >
        <h4 id="terms-virtual-h" className={s.partHeading}>
          Virtual items, coins and gameplay
        </h4>
        <p className={s.body}>
          In-game coins, Collection Play cards, unopened packs and prediction
          stakes exist only inside Spellwake. They have no real-world monetary
          value, cannot be bought with real money and cannot be sold, cashed out
          or traded outside the app. Formats, seasonal supply rules and daily
          AI-bot allowances may evolve as Spellwake grows.
        </p>
      </section>
      <section
        id="terms-purchases"
        className={s.part}
        aria-labelledby="terms-purchases-h"
      >
        <h4 id="terms-purchases-h" className={s.partHeading}>
          Cosmetics and supporter memberships
        </h4>
        <MaterialCommitment />
        <ul className={s.promises}>
          <li className={s.promise}>
            Optional cosmetics are sold individually through Stripe or Ko-fi in real
            money, with no premium currency. Optional supporter memberships are
            managed through Patreon.
          </li>
          <li className={s.promise}>
            Cosmetics unlocked through a supporter tier stay in your account
            after normal cancellation. Your supporter frame, Discord role and
            higher AI bot allowance require an active membership.
          </li>
          <li className={s.promise}>
            If a payment is refunded or reversed, the cosmetic grant tied to
            that payment is removed. Refunds follow applicable law and our
            payment providers’ rules.
          </li>
        </ul>
      </section>
      <section
        id="terms-conduct"
        className={s.part}
        aria-labelledby="terms-conduct-h"
      >
        <h4 id="terms-conduct-h" className={s.partHeading}>
          Conduct, bans and appeals
        </h4>
        <p className={s.body}>
          Treat other players with respect everywhere on Spellwake, including
          matches, chat, trades, usernames, and deck names. We don’t put up with
          harassment, hate speech, cheating, real-world trading, draft pod
          collusion, rapid Turn-0/1 forfeit botting, deliberate client-spam
          exploits, or abusing the system.
        </p>
        <p className={s.body}>
          If you cross that line, we reserve the right to apply cooldowns,
          forfeit matches, or restrict or ban your account, regardless of your
          Patreon membership, cosmetic purchases or supporter status, with no
          refund except where required by law. If you think a ban was a mistake,
          you can appeal for review.
        </p>
      </section>
      <section
        id="terms-liability"
        className={s.part}
        aria-labelledby="terms-liability-h"
      >
        <h4 id="terms-liability-h" className={s.partHeading}>
          Availability, server faults and liability
        </h4>
        <p className={s.body}>
          Spellwake is provided “as is” and “as available.” We work to keep
          games reliable and data safe, but we cannot guarantee uninterrupted or
          error-free service or compensate for your own local network or device
          issues.
        </p>
        <p className={s.body}>
          When a verified Spellwake server crash or operational outage interrupts
          a live Collection Play Limited, Swiss or Ante match, we pause match
          clocks, mark unrecoverable games as no-contest, and automatically
          restore your escrowed or burned in-game coin and pack entries without
          penalizing honest players. Confirmed rules-engine, RNG or matchmaking
          bugs affecting live play are disclosed publicly in our changelogs and
          incident notes.
        </p>
        <p className={s.body}>
          To the extent permitted by law, Spellwake and its contributors are not
          liable for indirect or incidental damages, lost virtual items or
          service interruptions.
        </p>
      </section>
      <section
        id="notice-wizards"
        className={s.part}
        aria-labelledby="notice-wizards-h"
      >
        <h4 id="notice-wizards-h" className={s.partHeading}>
          Wizards of the Coast &amp; independence
        </h4>
        {/* Wording required by Wizards’ Fan Content Policy. Keep it exact. */}
        <p className={s.quoted}>
          Spellwake is unofficial Fan Content permitted under the Fan Content
          Policy. Not approved/endorsed by Wizards. Portions of the materials
          used are property of Wizards of the Coast. ©Wizards of the Coast LLC.
        </p>
        <p className={s.body}>
          Spellwake is an independent digital tabletop and is not affiliated
          with, sponsored by, operated by, or acting on behalf of Wizards of the
          Coast LLC or Hasbro, Inc. in any capacity. All gameplay simulation,
          matchmaking, and tabletop software run on Spellwake’s own independent,
          proprietary rules engine.
        </p>
        <Address href={FAN_CONTENT_POLICY} />
      </section>
      <section
        id="notice-scryfall"
        className={s.part}
        aria-labelledby="notice-scryfall-h"
      >
        <h4 id="notice-scryfall-h" className={s.partHeading}>
          Third-party data providers
        </h4>
        <p className={s.body}>
          Card images, oracle metadata, set and mana symbols, and catalog
          information are sourced from independent third-party data providers
          such as Scryfall and MTGJSON. Spellwake isn’t produced, maintained, or
          endorsed by Scryfall or MTGJSON.
        </p>
        <div className={s.linkRow}>
          <Address href={SCRYFALL} />
          <Address href={MTGJSON} />
        </div>
      </section>
    </>
  );
}

const SECTION_PATH: Record<PolicySection, string> = {
  agreement: "/agreement",
  privacy: "/privacy",
  terms: "/terms",
};

function PolicyReader({
  section,
  onSectionChange,
}: {
  section: PolicySection;
  onSectionChange: (section: PolicySection) => void;
}): ReactElement {
  const id = useId();
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const tabRefs = useRef<Record<PolicySection, HTMLButtonElement | null>>({
    agreement: null,
    privacy: null,
    terms: null,
  });

  const entries = OUTLINE_ENTRIES[section];
  const [activeAnchor, setActiveAnchor] = useState<string>(entries[0]?.id ?? "");
  const lockedAnchorRef = useRef<string | null>(null);
  const unlockTimerRef = useRef<number | null>(null);

  const clearAnchorLock = useCallback(() => {
    lockedAnchorRef.current = null;
    if (unlockTimerRef.current !== null) {
      window.clearTimeout(unlockTimerRef.current);
      unlockTimerRef.current = null;
    }
  }, []);

  // Reset scroll position and active outline anchor whenever the document tab changes.
  useEffect(() => {
    clearAnchorLock();
    const firstId = OUTLINE_ENTRIES[section][0]?.id ?? "";
    setActiveAnchor(firstId);
    if (scrollRef.current) {
      scrollRef.current.scrollTop = 0;
    }
  }, [section, clearAnchorLock]);

  useEffect(() => clearAnchorLock, [clearAnchorLock]);

  // Track which section heading is currently active while scrolling.
  const handleScroll = useCallback(() => {
    if (lockedAnchorRef.current !== null) return;
    const container = scrollRef.current;
    if (!container) return;

    const currentEntries = OUTLINE_ENTRIES[section];
    if (currentEntries.length === 0) return;

    const atBottom =
      container.scrollTop + container.clientHeight >=
      container.scrollHeight - 24;
    if (atBottom) {
      const last = currentEntries[currentEntries.length - 1];
      if (last) setActiveAnchor(last.id);
      return;
    }

    const containerTop = container.getBoundingClientRect().top;
    let activeId = currentEntries[0]?.id ?? "";
    for (const entry of currentEntries) {
      const el = document.getElementById(entry.id);
      if (!el) continue;
      if (el.getBoundingClientRect().top - containerTop <= 72) {
        activeId = entry.id;
      } else {
        break;
      }
    }
    setActiveAnchor(activeId);
  }, [section]);

  const scrollToAnchor = useCallback(
    (targetId: string) => {
      const container = scrollRef.current;
      const target = document.getElementById(targetId);
      if (!container || !target) return;

      const prefersReduced =
        typeof window !== "undefined" &&
        window.matchMedia("(prefers-reduced-motion: reduce)").matches;

      const containerTop = container.getBoundingClientRect().top;
      const targetTop = target.getBoundingClientRect().top;
      const nextTop = Math.max(
        0,
        container.scrollTop + (targetTop - containerTop) - 24,
      );

      clearAnchorLock();
      lockedAnchorRef.current = targetId;
      setActiveAnchor(targetId);
      unlockTimerRef.current = window.setTimeout(() => {
        lockedAnchorRef.current = null;
        unlockTimerRef.current = null;
      }, 650);

      container.scrollTo({
        top: nextTop,
        behavior: prefersReduced ? "auto" : "smooth",
      });
    },
    [clearAnchorLock],
  );

  const handleTabKeyDown = useCallback(
    (event: KeyboardEvent<HTMLButtonElement>, currentIndex: number) => {
      const count = POLICY_SECTIONS.length;
      let nextIndex: number | null = null;
      if (event.key === "ArrowDown" || event.key === "ArrowRight") {
        nextIndex = (currentIndex + 1) % count;
      } else if (event.key === "ArrowUp" || event.key === "ArrowLeft") {
        nextIndex = (currentIndex - 1 + count) % count;
      } else if (event.key === "Home") {
        nextIndex = 0;
      } else if (event.key === "End") {
        nextIndex = count - 1;
      }
      if (nextIndex === null) return;
      event.preventDefault();
      const nextSection = POLICY_SECTIONS[nextIndex];
      if (!nextSection) return;
      onSectionChange(nextSection);
      tabRefs.current[nextSection]?.focus();
    },
    [onSectionChange],
  );

  const prefersReduced = useReducedMotion() ?? false;
  const tabTransition = prefersReduced
    ? { duration: 0 }
    : { type: "spring" as const, stiffness: 420, damping: 34, mass: 0.8 };

  return (
    <div className={s.splitContainer}>
      <div className={s.splitRoot} data-policy-commitment={section}>
          <aside className={s.rail} aria-label="Policy navigation">
            <div className={s.logoWrap}>
              <img
                className={s.logo}
                src={asset("logo.svg")}
                alt="Spellwake"
                draggable={false}
              />
            </div>

            <div
              role="tablist"
              aria-label="Policy documents"
              aria-orientation="vertical"
              className={s.docTabs}
            >
              {POLICY_SECTIONS.map((item, index) => {
                const isSelected = item === section;
                return (
                  <button
                    key={item}
                    ref={(node) => {
                      tabRefs.current[item] = node;
                    }}
                    type="button"
                    role="tab"
                    id={`${id}-tab-${item}`}
                    aria-selected={isSelected}
                    aria-controls={`${id}-panel`}
                    tabIndex={isSelected ? 0 : -1}
                    className={s.docTab}
                    onClick={() => onSectionChange(item)}
                    onKeyDown={(event) => handleTabKeyDown(event, index)}
                  >
                    {isSelected && (
                      <>
                        <motion.span
                          layoutId={`${id}-doc-bg`}
                          className={s.docTabActiveBg}
                          transition={tabTransition}
                          aria-hidden="true"
                        />
                        <motion.span
                          layoutId={`${id}-doc-bar`}
                          className={s.docTabActiveBar}
                          transition={tabTransition}
                          aria-hidden="true"
                        />
                      </>
                    )}
                    <span className={s.docTabDiamond} aria-hidden="true" />
                    <span>{SECTION_LABEL[item]}</span>
                  </button>
                );
              })}
            </div>

            <div className={s.railDivider} aria-hidden="true" />

            <nav className={s.outlineGroup} aria-label="On this page">
              <p className={s.outlineLabel}>On this page</p>
              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={section}
                  initial={prefersReduced ? false : { opacity: 0, y: 6 }}
                  animate={{
                    opacity: 1,
                    y: 0,
                    transition: {
                      duration: prefersReduced ? 0 : m.duration.settle * 0.85,
                      ease: m.ease.arrive,
                    },
                  }}
                  exit={
                    prefersReduced
                      ? { opacity: 0 }
                      : {
                          opacity: 0,
                          y: -4,
                          transition: {
                            duration: m.duration.feedback * 0.55,
                            ease: m.ease.depart,
                          },
                        }
                  }
                >
                  {entries.map((entry) => {
                    const isActive = activeAnchor === entry.id;
                    return (
                      <button
                        key={entry.id}
                        type="button"
                        className={s.outlineLink}
                        data-active={isActive ? "true" : "false"}
                        aria-current={isActive ? "location" : undefined}
                        onClick={() => scrollToAnchor(entry.id)}
                      >
                        {isActive && (
                          <motion.span
                            layoutId={`${id}-outline-tick-${section}`}
                            className={s.outlineActiveTick}
                            transition={tabTransition}
                            aria-hidden="true"
                          />
                        )}
                        {entry.label}
                      </button>
                    );
                  })}
                </motion.div>
              </AnimatePresence>
            </nav>
          </aside>

          <div className={s.readerPane}>
            <div
              ref={scrollRef}
              role="tabpanel"
              id={`${id}-panel`}
              aria-labelledby={`${id}-tab-${section}`}
              className={s.readingScroll}
              tabIndex={0}
              onScroll={handleScroll}
              onWheel={clearAnchorLock}
              onTouchStart={clearAnchorLock}
            >
              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={section}
                  className={s.readingContent}
                  initial={prefersReduced ? false : { opacity: 0, y: 10 }}
                  animate={{
                    opacity: 1,
                    y: 0,
                    transition: {
                      duration: prefersReduced ? 0 : m.duration.settle,
                      ease: m.ease.arrive,
                    },
                  }}
                  exit={
                    prefersReduced
                      ? { opacity: 0 }
                      : {
                          opacity: 0,
                          y: -6,
                          transition: {
                            duration: m.duration.feedback * 0.6,
                            ease: m.ease.depart,
                          },
                        }
                  }
                >
                  {section === "agreement" ? (
                    <CommunityAgreement />
                  ) : section === "privacy" ? (
                    <PrivacyPolicy />
                  ) : (
                    <TermsAndConditions />
                  )}
                </motion.div>
              </AnimatePresence>
            </div>
          </div>
      </div>
    </div>
  );
}

/**
 * Policy & Commitment: Spellwake's community agreement, privacy policy, and
 * terms & conditions (including required third-party notices) on the shared
 * two-tone obsidian Split-Stage modal shell.
 */
export function PolicyCommitmentDialog({
  section,
  onSectionChange,
  onClose,
  returnFocusRef,
}: {
  section: PolicySection;
  onSectionChange: (section: PolicySection) => void;
  onClose: () => void;
  /** The control to return focus to on closing, when the opener is gone. */
  returnFocusRef?: RefObject<HTMLElement | null>;
}): ReactElement {
  return (
    <Dialog
      open
      title="Policy & Terms"
      chrome="bare"
      className={s.modalShell}
      onClose={onClose}
      {...(returnFocusRef ? { returnFocusRef } : {})}
    >
      <PolicyReader section={section} onSectionChange={onSectionChange} />
    </Dialog>
  );
}

/**
 * Public standalone Policy & Terms route (`/agreement`, `/privacy`, `/terms`, `/policy`).
 * Shares the exact same single-source policy content as `PolicyCommitmentDialog`.
 */
export function PolicyPage({
  section,
}: {
  section: PolicySection;
}): ReactElement {
  const navigate = useNavigate();
  return (
    <section className={s.pageScene} aria-label={SECTION_LABEL[section]}>
      <div className={s.pageFrame}>
        <div className={s.pageTopBar}>
          <Link to="/" className={s.pageBackLink}>
            <ArrowLeft size={15} aria-hidden="true" />
            <span>Return to Spellwake</span>
          </Link>
        </div>
        <div className={s.pageShell}>
          <PolicyReader
            section={section}
            onSectionChange={(next) => {
              void navigate(SECTION_PATH[next]);
            }}
          />
        </div>
      </div>
    </section>
  );
}
