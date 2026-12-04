import {
  useEffect,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { parseAsString, useQueryState } from "nuqs";
import { motion, useReducedMotion } from "motion/react";
import { preloadPackStage } from "@spellwake/booster-pack";
import { SealedProduct3D } from "@spellwake/sealed-products";
import { Play } from "@spellwake/ui/icons";
import {
  ActionButton,
  EmptyState,
  FeedbackMessages,
  SelectMenu,
  SplitStageBackdrop,
  TextField,
} from "@spellwake/ui";
import { packsLabel, type PacksSource } from "../../collection/pack-sources";
import { useShellLayout } from "../../lib/display-scale";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { PackOpening } from "./PackOpening";
import {
  buildSealedProductSkin,
  SealedProductStill,
} from "./SealedProductStill";
import { useSetSymbol } from "./pack-assets";
import * as s from "./packs.css";
import * as cards from "../cards/cards.css";

const ALL_SETS = "All sets";
const STAGGERED_TILES = 8;
const LOADING_TILES = 4;
const GAP_COPY = {
  "signed-out": {
    title: "Sign in to see your packs",
    description: "Your packs are saved to your account.",
  },
  unregistered: {
    title: "Finish creating your account",
    description: "Choose a username to start collecting.",
  },
} as const;

/**
 * Collection Packs: the owned packs, searched and narrowed by set, each with
 * Open pack. Opening starts at once, one pack at a time, on a stage over the
 * library that stays until the opening is resolved.
 */
export function PacksPage({ source }: { source: PacksSource }): ReactElement {
  const [query, setQuery] = useQueryState("q", parseAsString.withDefault(""));
  const [setName, setSetName] = useQueryState("set", parseAsString);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const isCompact = useShellLayout() === "compact";
  const searchRegion = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  useScrollTopOnChange(scrollRef, `${query}|${setName ?? ""}`);
  const ready = source.status === "ready" ? source : null;
  // Only packs that can be opened now: those in a trade or listed are not counted.
  const packs = (ready?.packs ?? []).filter((pack) => pack.available > 0);
  // The set menu lists the sets owned, and stays the same while searching.
  const sets = [...new Set(packs.map((pack) => pack.setName))];
  const chosenSet = setName && sets.includes(setName) ? setName : null;
  const needle = query.trim().toLowerCase();
  const visible = packs.filter(
    (pack) =>
      (chosenSet === null || pack.setName === chosenSet) &&
      [pack.setName, pack.product, pack.setCode ?? ""].some((text) =>
        text.toLowerCase().includes(needle),
      ),
  );
  const selected =
    visible.find((pack) => pack.id === selectedId) ?? visible[0] ?? null;
  const selectedSymbol = useSetSymbol(
    selected?.setCode ?? null,
    selected?.setName ?? "",
  );
  const isFiltered = needle !== "" || chosenSet !== null;
  const opening = ready?.opening ?? null;
  // Fetch the 3D opening once the library has settled, so Open pack starts at once.
  const reduce = useReducedMotion() ?? false;
  const canOpen = !!ready?.canOpen && packs.some((pack) => pack.available > 0);
  useEffect(() => {
    if (reduce || !canOpen) return;
    const timer = window.setTimeout(preloadPackStage, 1200);
    return () => window.clearTimeout(timer);
  }, [reduce, canOpen]);
  const openingPack = packs.find((pack) => pack.id === opening?.packId);

  function clearFilters(): void {
    void setQuery(null);
    void setSetName(null);
    searchRegion.current?.querySelector("input")?.focus();
  }

  return (
    <section className={s.page} aria-labelledby="packs-heading">
      <div className={s.main}>
        <h1
          id="packs-heading"
          className={s.srOnly}
          tabIndex={-1}
          data-packs-heading=""
        >
          Packs
        </h1>
        <div className={s.toolbar}>
          <div className={s.search} ref={searchRegion}>
            <TextField
              type="search"
              label="Search packs"
              placeholder="Search packs…"
              value={query}
              onValueChange={(value) => void setQuery(value || null)}
              hideLabel
              treatment="compact-form"
            />
          </div>
          <SelectMenu
            label="Set"
            value={chosenSet ?? ALL_SETS}
            options={[ALL_SETS, ...sets].map((value) => ({
              value,
              label: value,
            }))}
            onValueChange={(value) =>
              void setSetName(value === ALL_SETS ? null : value)
            }
            disabled={!ready}
          />
        </div>

        {source.status === "loading" ? (
          <div className={s.scroll} role="status" aria-label="Loading packs">
            <ul className={s.grid} aria-hidden="true">
              {Array.from({ length: LOADING_TILES }, (_, index) => (
                <li key={index} className={s.tile}>
                  <span className={s.wrapperSlot}>
                    <span className={s.blank} />
                  </span>
                </li>
              ))}
            </ul>
          </div>
        ) : visible.length > 0 ? (
          <div
            ref={scrollRef}
            className={s.scroll}
            role="region"
            aria-label="Pack library"
            tabIndex={-1}
          >
            <ul className={s.grid}>
              {visible.map((pack, index) => {
                const isSelected = selected?.id === pack.id;
                return (
                  <motion.li
                    key={pack.id}
                    className={s.tile}
                    initial={{ opacity: 0, y: 12 }}
                    animate={{ opacity: 1, y: 0 }}
                    transition={{
                      duration: 0.28,
                      ease: [0.22, 1, 0.36, 1],
                      delay: Math.min(index, STAGGERED_TILES) * 0.04,
                    }}
                  >
                    <button
                      type="button"
                      className={s.tileButton}
                      aria-pressed={isSelected}
                      onClick={(event) => {
                        setSelectedId(pack.id);
                        if (isCompact && ready?.canOpen && pack.available >= 1 && !opening) {
                          opener.current = event.currentTarget;
                          ready.open(pack.id);
                        }
                      }}
                      onPointerMove={(event) => {
                        const rect = event.currentTarget.getBoundingClientRect();
                        const nx =
                          (event.clientX - rect.left) / Math.max(1, rect.width) -
                          0.5;
                        const ny =
                          (event.clientY - rect.top) / Math.max(1, rect.height) -
                          0.5;
                        event.currentTarget.style.setProperty(
                          "--sw-tilt-x",
                          `${(-ny * 12).toFixed(2)}deg`,
                        );
                        event.currentTarget.style.setProperty(
                          "--sw-tilt-y",
                          `${(nx * 14).toFixed(2)}deg`,
                        );
                        event.currentTarget.style.setProperty(
                          "--sw-tilt-scale",
                          "1.04",
                        );
                      }}
                      onPointerLeave={(event) => {
                        event.currentTarget.style.setProperty(
                          "--sw-tilt-x",
                          "0deg",
                        );
                        event.currentTarget.style.setProperty(
                          "--sw-tilt-y",
                          "0deg",
                        );
                        event.currentTarget.style.setProperty(
                          "--sw-tilt-scale",
                          "1",
                        );
                      }}
                    >
                      <span className={s.wrapperSlot}>
                        <SealedProductStill
                          setCode={pack.setCode ?? "MTG"}
                          setName={pack.setName}
                          title={pack.product}
                          productLine="play_booster"
                          modelKind="booster_pack"
                          artUrl={pack.keyArtUrl ?? null}
                        />
                        <span className={cards.count} aria-hidden="true">
                          ×{pack.available}
                        </span>
                      </span>
                      <h2 className={s.setName}>{pack.setName}</h2>
                      <p className={s.packProductSub}>{pack.product}</p>
                      <p className={s.srOnly}>{packsLabel(pack.available)}</p>
                    </button>
                  </motion.li>
                );
              })}
            </ul>
          </div>
        ) : (
          <div className={s.center}>
            {source.status === "signed-out" ||
            source.status === "unregistered" ? (
              <EmptyState {...GAP_COPY[source.status]} />
            ) : source.status === "unavailable" ||
              ready?.isUnread ? null : isFiltered && packs.length > 0 ? (
              <div>
                <p className={s.quietTitle}>No matching packs</p>
                <button
                  type="button"
                  className={s.textLink}
                  onClick={clearFilters}
                >
                  Clear filters
                </button>
              </div>
            ) : (
              <EmptyState
                title="No packs yet"
                description="Packs you own will appear here."
              />
            )}
          </div>
        )}
      </div>

      {!isCompact && selected && (
        <aside className={cards.inspector} aria-label="Pack details">
          <SplitStageBackdrop artUrl={selected.keyArtUrl ?? null} />
          <div className={cards.inspectorBody}>
            <div className={s.inspectorStage}>
              <SealedProduct3D
                kind="booster_pack"
                skin={buildSealedProductSkin({
                  setCode: selected.setCode ?? "MTG",
                  setName: selected.setName,
                  title: selected.product,
                  productLine: "play_booster",
                  symbolUrl: selectedSymbol.url,
                  artUrl: selected.keyArtUrl ?? null,
                })}
                size={248}
                interactive
              />
            </div>
            <h2 className={s.inspectorTitle}>{selected.product}</h2>
            <p className={s.inspectorMeta}>
              {`${selected.setName} · ${packsLabel(selected.available)}`}
            </p>
            <div className={s.inspectorAction}>
              <ActionButton
                treatment="compact-form"
                icon={<Play fill="currentColor" />}
                aria-label={`Open a ${selected.product}`}
                disabled={
                  !ready?.canOpen || selected.available < 1 || !!opening
                }
                onClick={(event) => {
                  opener.current = event.currentTarget;
                  ready?.open(selected.id);
                }}
              >
                Open pack
              </ActionButton>
            </div>
          </div>
        </aside>
      )}

      <FeedbackMessages
        label="Packs messages"
        presentation="toast"
        items={
          ready?.notice
            ? [
                {
                  id: "notice",
                  text: ready.notice,
                  onDismiss: ready.dismissNotice,
                },
              ]
            : source.status === "unavailable"
              ? [{ id: "unavailable", text: "Couldn’t load packs." }]
              : []
        }
      />
      {opening && ready && (
        <PackOpening
          opening={opening}
          setName={openingPack?.setName}
          setCode={openingPack?.setCode ?? null}
          canOpenAnother={
            !!openingPack && openingPack.available > 0 && ready.canOpen
          }
          onCheck={ready.checkOpening}
          onClose={ready.closeOpening}
          onOpenAnother={() => {
            const packId = opening.packId;
            ready.closeOpening();
            ready.open(packId);
          }}
          returnFocusRef={opener}
        />
      )}
    </section>
  );
}
