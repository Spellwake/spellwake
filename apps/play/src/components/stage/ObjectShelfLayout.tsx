import type { ReactElement, ReactNode, RefObject } from "react";
import { motion } from "motion/react";
import { Play, Plus, Upload } from "@spellwake/ui/icons";
import { ActionButton, LoadingShape, LoadingState, TextField, Tooltip } from "@spellwake/ui";
import * as s from "../../routes/collection/deck-shelf.css";

const STAGGERED_TILES = 9;

/**
 * Shared 3D object shelf shell for Collection & Open Play Decks and Cubes.
 * Locks toolbar rhythm, search/filter proportions, gold primary CTA, and
 * centered 1..6-column 3D box shelf grid across every shelf route.
 */
export function ObjectShelfLayout({
  mode,
  label,
  searchLabel,
  searchPlaceholder,
  searchValue,
  onSearchChange,
  searchRegionRef,
  filterControl,
  importLabel,
  importIcon = <Upload />,
  importDisabled,
  onImportClick,
  createLabel,
  createDisabled,
  onCreateClick,
  scrollRef,
  listLabel,
  loading = false,
  loadingLabel,
  hasItems,
  items,
  listFooter,
  empty,
  children,
}: {
  mode: "open" | "collection";
  label: string;
  searchLabel: string;
  searchPlaceholder: string;
  searchValue: string;
  onSearchChange: (value: string) => void;
  searchRegionRef?: RefObject<HTMLDivElement | null>;
  filterControl: ReactNode;
  importLabel: string;
  importIcon?: ReactNode;
  importDisabled: boolean;
  onImportClick: () => void;
  createLabel: string;
  createDisabled: boolean;
  onCreateClick: () => void;
  scrollRef: RefObject<HTMLDivElement | null>;
  listLabel: string;
  loading?: boolean;
  loadingLabel?: string;
  hasItems: boolean;
  items: ReactNode;
  listFooter?: ReactNode;
  empty: ReactNode;
  children?: ReactNode;
}): ReactElement {
  return (
    <section className={s.page} data-mode={mode} aria-label={label}>
      <div className={s.toolbar}>
        <div className={s.search} ref={searchRegionRef}>
          <TextField
            type="search"
            label={searchLabel}
            placeholder={searchPlaceholder}
            value={searchValue}
            onValueChange={onSearchChange}
            hideLabel
            treatment="toolbar"
          />
        </div>
        <div className={`${s.format} ${s.formatWide}`}>{filterControl}</div>
        <ActionButton
          icon={importIcon}
          disabled={importDisabled}
          onClick={onImportClick}
        >
          {importLabel}
        </ActionButton>
        <ActionButton
          emphasis="primary"
          icon={<Plus />}
          disabled={createDisabled}
          onClick={onCreateClick}
        >
          {createLabel}
        </ActionButton>
      </div>

      {loading ? (
        <div
          ref={scrollRef}
          className={s.scroll}
          role="region"
          aria-label={listLabel}
        >
          <LoadingState label={loadingLabel ?? `Loading ${label.toLowerCase()}`}>
            <div className={s.grid}>
              {[0, 1, 2].map((index) => (
                <article key={index} className={s.deck}>
                  <div className={s.boxWrap}>
                    <span className={s.boxStage}>
                      <span className={s.boxStatus} aria-hidden="true" />
                    </span>
                  </div>
                  <div className={s.caption}>
                    <div
                      className={s.title}
                      style={{ display: "flex", flexDirection: "column", gap: "8px" }}
                    >
                      <LoadingShape width="64%" height="26px" tone="bright" />
                      <LoadingShape width="42%" height="18px" />
                    </div>
                    <span className={s.play}>
                      <LoadingShape width="88px" height="42px" />
                    </span>
                  </div>
                </article>
              ))}
            </div>
          </LoadingState>
          {listFooter}
        </div>
      ) : hasItems ? (
        <div
          ref={scrollRef}
          className={s.scroll}
          role="region"
          aria-label={listLabel}
          tabIndex={0}
        >
          <div className={s.grid}>{items}</div>
          {listFooter}
        </div>
      ) : (
        empty
      )}

      {children}
    </section>
  );
}

/** Bullet-list body for multi-issue tooltips across shelves and builders. */
export function IssueTooltipList({
  items,
}: {
  items: readonly string[];
}): ReactElement {
  return (
    <ul className={s.issueTooltipList}>
      {items.map((item, idx) => (
        <li key={idx} className={s.issueTooltipItem}>
          {item}
        </li>
      ))}
    </ul>
  );
}

/**
 * Shared 3D shelf tile: renders a DeckBox or CubeBox with staggered arrival,
 * serif title, format/count subtitle, and quiet compact primary action button.
 * When `issues` is non-empty, replaces the primary action button with an
 * identically framed "Issues [N]" button with a multi-line bullet-list tooltip.
 */
export function ShelfTile({
  index,
  title,
  titleEnd,
  subtitle,
  subtitleClassName,
  actionLabel,
  actionAriaLabel,
  onAction,
  onOpenIssues,
  box,
  issues,
}: {
  index: number;
  title: string;
  titleEnd?: ReactNode;
  subtitle: string;
  subtitleClassName?: string;
  actionLabel: string;
  actionAriaLabel: string;
  onAction: () => void;
  /** Called when clicking the "Issues" button (defaults to `onAction`). */
  onOpenIssues?: () => void;
  box: ReactNode;
  /** Optional list of legality/playability issues; replaces the action button with "Issues [N]". */
  issues?: readonly string[] | null;
}): ReactElement {
  const issueList = issues && issues.length > 0 ? issues : null;
  const issuePlainText = issueList ? issueList.map((i) => `• ${i}`).join("\n") : "";
  return (
    <motion.article
      className={s.deck}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      transition={{
        duration: 0.22,
        ease: [0.22, 1, 0.36, 1],
        delay: Math.min(index, STAGGERED_TILES) * 0.024,
      }}
    >
      <div className={s.boxWrap}>{box}</div>
      <div className={s.caption}>
        <div className={s.title}>
          <h2 className={s.name}>
            {title}{titleEnd}
          </h2>
          <p
            className={
              subtitleClassName
                ? `${s.formatLine} ${subtitleClassName}`
                : s.formatLine
            }
          >
            {subtitle}
          </p>
        </div>
        <span className={s.play}>
          {issueList ? (
            <Tooltip
              text={issuePlainText}
              body={<IssueTooltipList items={issueList} />}
              placement="bottom"
              aria-label={`${title}: ${issueList.length} ${issueList.length === 1 ? "issue" : "issues"}`}
              className={s.issueButton}
              onClick={onOpenIssues ?? onAction}
            >
              <span>Issues</span>
              <span className={s.issueBadgeCount}>{issueList.length}</span>
            </Tooltip>
          ) : (
            <ActionButton
              treatment="compact-form"
              icon={<Play fill="currentColor" />}
              aria-label={actionAriaLabel}
              data-ui-sound="menu"
              onClick={onAction}
            >
              {actionLabel}
            </ActionButton>
          )}
        </span>
      </div>
    </motion.article>
  );
}

export { s as shelfStyles };
