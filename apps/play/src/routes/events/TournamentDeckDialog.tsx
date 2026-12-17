import { useEffect, useMemo, useRef, useState } from "react";
import { Dialog } from "@spellwake/ui";
import {
  BuilderListPane,
  focusBuilderEntry,
  useBuilderArrowNavigation,
  type BuilderListGroup,
  type BuilderListItem,
} from "../../components/builder";
import {
  CardZoomOverlay,
  type CardZoomCard,
  type CardZoomOrigin,
} from "../cards/CardZoomOverlay";
import type { EventCard } from "./event-types";
import * as s from "./tournament-hub.css";

type DeckGroupBy = "mana" | "type" | "color";
type DeckSortBy = "mana" | "name";
type DeckViewMode = "list" | "cards";

const DECK_GROUP_OPTIONS: readonly { value: DeckGroupBy; label: string }[] = [
  { value: "mana", label: "Mana value" },
  { value: "type", label: "Type" },
  { value: "color", label: "Color" },
];

const DECK_SORT_OPTIONS: readonly { value: DeckSortBy; label: string }[] = [
  { value: "mana", label: "Mana value" },
  { value: "name", label: "Name" },
];

const MANA_GROUP_ORDER = ["1 or less", "2", "3", "4", "5", "6+", "Lands"];
const TYPE_GROUP_ORDER = [
  "Creatures",
  "Planeswalkers",
  "Instants",
  "Sorceries",
  "Artifacts",
  "Enchantments",
  "Lands",
  "Other",
];
const COLOR_GROUP_ORDER = [
  "White",
  "Blue",
  "Black",
  "Red",
  "Green",
  "Multicolor",
  "Colorless",
  "Lands",
];
const COLOR_LABEL: Record<string, string> = {
  W: "White",
  U: "Blue",
  B: "Black",
  R: "Red",
  G: "Green",
  M: "Multicolor",
  C: "Colorless",
  L: "Lands",
};

function primaryTypeOf(typeLine: string): string {
  const lower = typeLine.toLowerCase();
  if (lower.includes("creature")) return "Creatures";
  if (lower.includes("planeswalker")) return "Planeswalkers";
  if (lower.includes("instant")) return "Instants";
  if (lower.includes("sorcery")) return "Sorceries";
  if (lower.includes("artifact")) return "Artifacts";
  if (lower.includes("enchantment")) return "Enchantments";
  if (lower.includes("land")) return "Lands";
  return "Other";
}

function manaGroupOf(card: EventCard): string {
  if (card.typeLine.toLowerCase().includes("land")) return "Lands";
  if (card.manaValue <= 1) return "1 or less";
  if (card.manaValue >= 6) return "6+";
  return String(card.manaValue);
}

function groupDeckCards(
  cards: readonly EventCard[],
  section: "main" | "sideboard",
  groupBy: DeckGroupBy,
  sortBy: DeckSortBy,
): readonly BuilderListGroup<BuilderListItem>[] {
  const byName = new Map<string, { sample: EventCard; count: number }>();
  for (const card of cards) {
    const existing = byName.get(card.name);
    if (existing) existing.count += 1;
    else byName.set(card.name, { sample: card, count: 1 });
  }

  const buckets = new Map<string, { sample: EventCard; count: number }[]>();
  for (const item of byName.values()) {
    const label =
      groupBy === "mana"
        ? manaGroupOf(item.sample)
        : groupBy === "type"
          ? primaryTypeOf(item.sample.typeLine)
          : (COLOR_LABEL[item.sample.color] ?? "Other");
    const bucket = buckets.get(label);
    if (bucket) bucket.push(item);
    else buckets.set(label, [item]);
  }

  const order =
    groupBy === "mana"
      ? MANA_GROUP_ORDER
      : groupBy === "type"
        ? TYPE_GROUP_ORDER
        : COLOR_GROUP_ORDER;
  const labels = Array.from(buckets.keys()).sort((a, bLabel) => {
    const ia = order.indexOf(a);
    const ib = order.indexOf(bLabel);
    if (ia !== -1 && ib !== -1) return ia - ib;
    if (ia !== -1) return -1;
    if (ib !== -1) return 1;
    return a.localeCompare(bLabel);
  });

  return labels.map((label) => {
    const list = [...(buckets.get(label) ?? [])].sort((a, bItem) =>
      sortBy === "mana"
        ? a.sample.manaValue - bItem.sample.manaValue ||
          a.sample.name.localeCompare(bItem.sample.name)
        : a.sample.name.localeCompare(bItem.sample.name),
    );
    const count = list.reduce((sum, x) => sum + x.count, 0);
    return {
      label,
      count,
      entries: list.map(({ sample, count: qty }): BuilderListItem => ({
        id: `${section}:${sample.name}`,
        name: sample.name,
        ...(sample.flavorName ? { flavorName: sample.flavorName } : {}),
        quantity: String(qty),
        removeOnDecrease: false,
        hideStepper: true,
        artUrl: sample.artUrl ?? null,
        faceUrl: sample.faceUrl ?? null,
        subLabel: sample.typeLine,
        cost: sample.cost,
        manaValue: sample.manaValue,
        ariaLabel: `Inspect ${sample.name}, ${qty} copies`,
      })),
    };
  });
}

function defaultCardZoomOrigin(): CardZoomOrigin {
  return { dx: 0, dy: 24, scale: 0.72, width: 340 };
}

export function TournamentDeckDialog({
  title,
  main,
  sideboard,
  onClose,
}: {
  title: string;
  main: readonly EventCard[];
  sideboard: readonly EventCard[];
  onClose: () => void;
}) {
  const [deckSection, setDeckSection] = useState<"main" | "sideboard">("main");
  const [deckView, setDeckView] = useState<DeckViewMode>("list");
  const [deckGroupBy, setDeckGroupBy] = useState<DeckGroupBy>("mana");
  const [deckSortBy, setDeckSortBy] = useState<DeckSortBy>("name");
  const [deckCollapsed, setDeckCollapsed] = useState<string[]>([]);
  const [selectedDeckEntry, setSelectedDeckEntry] = useState<string | null>(
    null,
  );
  const [zoomedCard, setZoomedCard] = useState<{
    card: CardZoomCard;
    origin: CardZoomOrigin;
  } | null>(null);
  const deckScrollRef = useRef<HTMLDivElement>(null);
  const emptySearchRef = useRef<HTMLDivElement>(null);

  const deckGroups = useMemo(
    () =>
      groupDeckCards(
        deckSection === "main" ? main : sideboard,
        deckSection,
        deckGroupBy,
        deckSortBy,
      ),
    [deckGroupBy, main, deckSection, sideboard, deckSortBy],
  );

  const deckEntryById = useMemo(() => {
    const map = new Map<string, BuilderListItem>();
    for (const g of deckGroups) {
      for (const e of g.entries) map.set(e.id, e);
    }
    return map;
  }, [deckGroups]);

  // Same shared keyboard navigation as Deck Builder for both List and Cards views.
  useBuilderArrowNavigation({
    disabled: Boolean(zoomedCard),
    view: deckView,
    groups: deckGroups,
    selectedEntryId: selectedDeckEntry,
    deckScrollRef,
    searchWrapRef: emptySearchRef,
    searchListRef: emptySearchRef,
    onExpandGroup: (label) =>
      setDeckCollapsed((prev) => prev.filter((x) => x !== label)),
    onSelectEntry: (entryId) => setSelectedDeckEntry(entryId),
    onHorizontalAction: () => {},
  });

  // Enter opens the selected card in CardZoomOverlay; Enter or Escape closes it and restores focus.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== "Enter") return;
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable)
      ) {
        return;
      }
      if (zoomedCard) {
        event.preventDefault();
        setZoomedCard(null);
        if (selectedDeckEntry)
          focusBuilderEntry(deckScrollRef, selectedDeckEntry);
        return;
      }
      if (!selectedDeckEntry) return;
      const insideDeck = Boolean(
        target && deckScrollRef.current?.contains(target),
      );
      const onOtherButton =
        !insideDeck && Boolean(target?.closest("button, a, [role='tab']"));
      if (onOtherButton) return;
      const entry = deckEntryById.get(selectedDeckEntry);
      if (!entry) return;
      event.preventDefault();
      setZoomedCard({
        card: {
          url: entry.faceUrl ?? null,
          name: entry.name,
          typeLine: entry.subLabel ?? null,
        },
        origin: defaultCardZoomOrigin(),
      });
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [deckEntryById, selectedDeckEntry, zoomedCard]);

  return (
    <Dialog
      open
      title={title}
      subtitle="Registered deck"
      className={s.deckDialog}
      onClose={() => {
        if (!zoomedCard) onClose();
      }}
    >
      <div className={s.deckBody}>
        <BuilderListPane<BuilderListItem>
          paneAriaLabel="Locked-in event deck"
          paneClassName={s.deckTabPane}
          tabsAriaLabel="Deck sections"
          scrollAriaLabel="Deck cards"
          layoutIdPrefix="hub-deck"
          scrollRef={deckScrollRef}
          sections={[
            {
              id: "main",
              label: "Main",
              count: main.length,
            },
            {
              id: "sideboard",
              label: "Sideboard",
              count: sideboard.length,
            },
          ]}
          activeSection={deckSection}
          onSectionChange={(v) => setDeckSection(v as "main" | "sideboard")}
          view={deckView}
          onViewChange={setDeckView}
          groupBy={deckGroupBy}
          groupOptions={DECK_GROUP_OPTIONS}
          onGroupByChange={(v) => setDeckGroupBy(v as DeckGroupBy)}
          sortBy={deckSortBy}
          sortOptions={DECK_SORT_OPTIONS}
          onSortByChange={(v) => setDeckSortBy(v as DeckSortBy)}
          groups={deckGroups}
          collapsed={deckCollapsed}
          onToggleGroup={(label) =>
            setDeckCollapsed((prev) =>
              prev.includes(label)
                ? prev.filter((x) => x !== label)
                : [...prev, label],
            )
          }
          onExpandGroup={(label) =>
            setDeckCollapsed((prev) => prev.filter((x) => x !== label))
          }
          selectedEntryId={selectedDeckEntry}
          onSelectEntry={(entry) => {
            setSelectedDeckEntry(entry.id);
            setZoomedCard({
              card: {
                url: entry.faceUrl ?? null,
                name: entry.name,
                typeLine: entry.subLabel ?? null,
              },
              origin: defaultCardZoomOrigin(),
            });
          }}
          onDecreaseEntry={() => {}}
          onIncreaseEntry={() => {}}
          emptyTitle="No cards in this section"
        />
      </div>
      <CardZoomOverlay
        portalTarget={deckScrollRef.current?.closest("dialog") ?? null}
        card={zoomedCard?.card ?? null}
        origin={zoomedCard?.origin ?? null}
        onClose={() => {
          setZoomedCard(null);
          if (selectedDeckEntry) {
            focusBuilderEntry(deckScrollRef, selectedDeckEntry);
          }
        }}
      />
    </Dialog>
  );
}
