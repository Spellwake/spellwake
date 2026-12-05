import type { ReactElement, ReactNode, RefObject } from "react";
import { motion } from "motion/react";
import { Play, Plus, Upload } from "@spellwake/ui/icons";
import {
  ActionButton,
  ObsidianButton,
  TextField,
  obsidianBrassTheme,
} from "@spellwake/ui";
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
  importDisabled,
  onImportClick,
  createLabel,
  createDisabled,
  onCreateClick,
  scrollRef,
  listLabel,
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
  importDisabled: boolean;
  onImportClick: () => void;
  createLabel: string;
  createDisabled: boolean;
  onCreateClick: () => void;
  scrollRef: RefObject<HTMLDivElement | null>;
  listLabel: string;
  hasItems: boolean;
  items: ReactNode;
  listFooter?: ReactNode;
  empty: ReactNode;
  children?: ReactNode;
}): ReactElement {
  return (
    <section
      className={`${obsidianBrassTheme} ${s.page}`}
      data-mode={mode}
      aria-label={label}
    >
      <div className={s.toolbar}>
        <div className={s.search} ref={searchRegionRef}>
          <TextField
            type="search"
            label={searchLabel}
            placeholder={searchPlaceholder}
            value={searchValue}
            onValueChange={onSearchChange}
            hideLabel
          />
        </div>
        <div className={`${s.format} ${s.formatWide}`}>{filterControl}</div>
        <ActionButton
          icon={<Upload />}
          disabled={importDisabled}
          onClick={onImportClick}
        >
          {importLabel}
        </ActionButton>
        <ObsidianButton
          variant="framedGold"
          disabled={createDisabled}
          onClick={onCreateClick}
        >
          <Plus size={19} aria-hidden="true" />
          {createLabel}
        </ObsidianButton>
      </div>

      {hasItems ? (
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

/**
 * Shared 3D shelf tile: renders a DeckBox or CubeBox with staggered arrival,
 * serif title, format/count subtitle, and quiet compact primary action button.
 */
export function ShelfTile({
  index,
  title,
  subtitle,
  actionLabel,
  actionAriaLabel,
  onAction,
  box,
}: {
  index: number;
  title: string;
  subtitle: string;
  actionLabel: string;
  actionAriaLabel: string;
  onAction: () => void;
  box: ReactNode;
}): ReactElement {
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
      {box}
      <div className={s.caption}>
        <div className={s.title}>
          <h2 className={s.name} title={title}>
            {title}
          </h2>
          <p className={s.formatLine}>{subtitle}</p>
        </div>
        <span className={s.play}>
          <ActionButton
            treatment="compact-form"
            icon={<Play fill="currentColor" />}
            aria-label={actionAriaLabel}
            onClick={onAction}
          >
            {actionLabel}
          </ActionButton>
        </span>
      </div>
    </motion.article>
  );
}

export { s as shelfStyles };
