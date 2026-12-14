import { useEffect, useRef, useState } from "react";
import type { AiQuotaStatus } from "@spellwake/application-contracts";
import {
  ArrowUpRight,
  ChevronDown,
  HourglassHalf,
  Patreon,
  X,
} from "@spellwake/ui/icons";
import { TableSeatAvatar } from "./TableAvatar";
import * as s from "./lineup.css";

function Membership({ short = false }: { short?: boolean }) {
  return (
    <a
      className={s.membership}
      href="https://www.patreon.com/spellwake/membership"
      target="_blank"
      rel="noopener noreferrer"
    >
      <Patreon size={14} />
      {short ? "More on Patreon" : "View tiers on Patreon"}
      <ArrowUpRight size={13} aria-hidden="true" />
    </a>
  );
}

/** Host-only match balance. Seating or editing bots never decrements it. */
export function LobbyAllowance({
  quota,
  checking,
  retry,
}: {
  quota: AiQuotaStatus | null;
  checking: boolean;
  retry: () => void;
}) {
  const [open, setOpen] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const close = () => {
    setOpen(false);
    trigger.current?.focus();
  };
  useEffect(() => {
    if (!open) return;
    const outside = (e: PointerEvent) => {
      if (e.target instanceof Node && !wrap.current?.contains(e.target))
        setOpen(false);
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        close();
      }
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", escape, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", escape, true);
    };
  }, [open]);
  const empty = quota?.remainingToday === 0;
  const basicCooldown = quota?.basicCooldown === true;
  const unlimited = quota?.displayUnlimited;
  const reset = quota
    ? new Date(quota.resetsAt).toLocaleTimeString(undefined, {
        hour: "numeric",
        minute: "2-digit",
        timeZoneName: "short",
      })
    : "";
  const summary = !quota
    ? checking
      ? "Checking…"
      : "Couldn’t check limit"
    : empty
      ? unlimited
        ? "Daily limit reached"
        : "Limit reached · 0 of " + quota.dailyLimit + " left"
      : unlimited
        ? "Unlimited"
        : quota.remainingToday + " of " + quota.dailyLimit + " left today";
  return (
    <div
      className={s.allowance}
      ref={wrap}
      onBlur={(e) => {
        if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget))
          setOpen(false);
      }}
    >
      {basicCooldown && (
        <div
          className={s.basicCooldownNotice}
          role="status"
          aria-label="Basic Bots cooling down"
        >
          <span className={s.basicCooldownSeal}>
            <TableSeatAvatar
              accountId={null}
              isBot
              aiTier="normal"
              diameter={44}
            />
            <span className={s.basicCooldownBadge} aria-hidden="true">
              <HourglassHalf size={11} />
            </span>
          </span>
          <span className={s.basicCooldownText}>
            <strong>Basic Bots cooling down</strong>
            <span>Available tomorrow · {reset}</span>
          </span>
        </div>
      )}
      <button
        type="button"
        className={s.usage}
        ref={trigger}
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <TableSeatAvatar
          accountId={null}
          isBot
          aiTier="advanced"
          diameter={60}
        />
        <span>
          <strong>Advanced Bot matches</strong>
          <span className={s.usageSummary}>
            <span role="status" data-empty={empty}>
              {summary}
            </span>
            <span className={s.usageToggle}>
              <span className={s.usageToggleLabel}>
                <span
                  className={s.usageToggleText}
                  data-hidden={open ? "true" : undefined}
                  aria-hidden={open || undefined}
                >
                  {empty ? "Details" : "More"}
                </span>
                <span
                  className={s.usageToggleText}
                  data-hidden={!open ? "true" : undefined}
                  aria-hidden={!open || undefined}
                >
                  Less
                </span>
              </span>
              <ChevronDown
                size={11}
                className={s.usageChevron}
                data-open={open ? "true" : undefined}
                aria-hidden="true"
              />
            </span>
          </span>
        </span>
      </button>
      {empty && (
        <div className={s.resetInfo}>
          Resets at {reset}
          {!unlimited && <Membership short />}
        </div>
      )}
      {!quota && !checking && (
        <button type="button" className={s.retry} onClick={retry}>
          Retry
        </button>
      )}
      {open && (
        <aside className={s.allowancePanel} aria-label="Advanced Bot matches">
          <header className={s.panelHeader}>
            <h2>
              {!quota
                ? "Usage unavailable"
                : empty
                  ? "Daily limit reached"
                  : "Advanced Bot matches"}
            </h2>
            <button type="button" aria-label="Close details" onClick={close}>
              <X size={17} />
            </button>
          </header>
          <div className={s.balance}>
            {quota && !unlimited && (
              <div>
                {quota.usedToday} used today
                <strong>
                  {quota.remainingToday} of {quota.dailyLimit} left
                </strong>
              </div>
            )}
            <span>
              {!quota
                ? "You can add Basic Bots while we check your allowance."
                : empty && basicCooldown
                  ? "Both Basic and Advanced Bots are cooling down until tomorrow."
                  : empty
                    ? "Bots default to Basic until your limit resets."
                    : unlimited
                      ? "Your membership includes unlimited Advanced Bot matches."
                      : "Each match counts once, even with several Advanced Bots."}
            </span>
            {quota && basicCooldown && !empty && (
              <span className={s.basicCooldownNote}>
                Basic Bots are cooling down until {reset}. Advanced Bots remain
                available.
              </span>
            )}
            {quota && !empty && !unlimited && (
              <>
                <span>Resets at {reset}</span>
                <Membership />
              </>
            )}
          </div>
        </aside>
      )}
    </div>
  );
}
