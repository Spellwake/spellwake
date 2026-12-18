import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  ActionButton,
  ActionMenu,
  SelectMenu,
  EmptyState,
  TextField,
  type MenuCommand,
} from "@spellwake/ui";
import {
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CircleUserRound,
  Crown,
  EllipsisVertical,
  Plus,
  X,
} from "@spellwake/ui/icons";
import {
  botTierLabel,
  formatBotName,
  isAdvancedBotTier,
} from "../../lib/bot-names";
import { TableSeatAvatar } from "./TableAvatar";
import { openTeams, teamIssue, teamOptions, seatReady, seatPages, type LobbySeat } from "./table-lineup";
import type {
  TableSummary,
  TableParticipantPreview as Player,
} from "./tables-types";
import * as s from "./lineup.css";

type Props = {
  table: TableSummary;
  players: readonly Player[];
  self: Player | null;
  blind: boolean;
  assigned: boolean;
  teamMode: boolean;
  compact: boolean;
  locked: boolean;
  allowLoanRetry: boolean;
  selectingDeck: boolean;
  canAdd: boolean;
  advanced: boolean;
  basicAvailable: boolean;
  checking: boolean;
  searchOpen: boolean;
  closeSearch: () => void;
  onProfile: (id: string) => void;
  onAdd: (
    index: number,
    tier: "normal" | "advanced",
    team: string | null,
  ) => void;
  onJoin: (participantId: string, team: string) => void;
  commands: (p: Player, isSelf: boolean) => MenuCommand[];
  onCommand: (p: Player, cmd: string) => void;
  loans: ReadonlyMap<string, readonly string[]>;
};

/** Window the roster so a large event only mounts the visible portraits. */
export function LobbyLineup({
  table,
  players,
  self,
  blind,
  assigned,
  teamMode,
  compact,
  locked,
  allowLoanRetry,
  selectingDeck,
  canAdd,
  advanced,
  basicAvailable,
  checking,
  searchOpen,
  closeSearch,
  onProfile,
  onAdd,
  onJoin,
  commands,
  onCommand,
  loans,
}: Props) {
  const pages = useMemo(
    () => seatPages(table, players, blind, assigned),
    [table, players, blind, assigned],
  );
  const home = Math.max(
    0,
    pages.findIndex((group) =>
      group.seats.some((seat) => seat.player === self && self),
    ),
  );
  const [selection, select] = useState<{
    assigned: boolean;
    page: number;
    found?: string;
  } | null>(null);
  const page =
    selection?.assigned === assigned
      ? Math.min(selection.page, pages.length - 1)
      : home;
  const group = pages[page]!;
  const [picker, setPicker] = useState(false);
  const stepper = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const [query, setQuery] = useState("");
  const large = table.targetSeats > 8 && !assigned;
  const dense = large || group.seats.length > 6;
  const diameter = large
    ? compact
      ? 127
      : 132
    : dense
      ? compact
        ? 145
        : 176
      : 187;
  const jump = (index: number, found?: string) => {
    select({ assigned, page: index, ...(found ? { found } : {}) });
    setPicker(false);
    if (picker) toggle.current?.focus();
  };
  useEffect(() => {
    if (!picker) return;
    const outside = (e: PointerEvent) => {
      if (e.target instanceof Node && !stepper.current?.contains(e.target))
        setPicker(false);
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setPicker(false);
        toggle.current?.focus();
      }
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", escape, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("keydown", escape, true);
    };
  }, [picker]);
  const results =
    searchOpen && !blind
      ? pages.flatMap((g, i) =>
          g.seats.flatMap(({ player }) =>
            player &&
            player.username.toLowerCase().includes(query.trim().toLowerCase())
              ? [{ player, i }]
              : [],
          ),
        )
      : [];
  function find(i: number, p: Player) {
    jump(i, p.id);
    closeSearch();
  }
  const chooseTeams = openTeams(table.tableProfileKey);
  const issue = teamIssue(table.tableProfileKey, players);
  function renderSeat(
    { index, player: p, anonymous }: LobbySeat,
    position: number,
    team: string | null = null,
    role?: string,
  ): ReactNode {
    const isSelf = !!p && p.id === self?.id;
    const isBot = p?.controllerKind === "ai";
    const hidden = blind && !isSelf && !(canAdd && isBot) && (anonymous || !!p);
    const host = !!p?.accountId && p.accountId === table.hostAccountId;
    const add = !p && !hidden && canAdd && !assigned;
    const canAddAnyBot = advanced || basicAvailable;
    const seatLabel = "Seat " + (assigned ? position + 1 : index + 1);
    const isReady = !!p && seatReady(table, p);
    const missing = table.cardSource === "constructed" && p &&
      (isBot ? !isReady : !p.deckSubmitted);
    function seatName() {
      if (hidden) return seatLabel;
      if (!p) {
        if (!add) return "Open seat";
        return !checking && !canAddAnyBot ? "Open seat" : "Add bot";
      }
      if (isSelf) return "You";
      return isBot ? formatBotName(p.id, p.aiTier) : p.username;
    }
    function seatStatus() {
      if (hidden) return "";
      if (!p) {
        if (!add) return "";
        if (checking) return "Checking…";
        if (!canAddAnyBot) return "Bots tomorrow";
        return advanced ? "Advanced" : "Basic";
      }
      if (!isBot && (blind || large)) return seatLabel;
      if (assigned) return "";
      if (missing && isSelf && selectingDeck) return "Selecting deck…";
      if (missing) return isBot ? "Deck unavailable" : "No deck";
      if (isBot) return botTierLabel(p.aiTier);
      return isReady ? "Ready" : "Not ready";
    }
    const name = seatName();
    const status = seatStatus();
    const ready =
      !hidden &&
      !blind &&
      isReady &&
      !assigned &&
      !missing &&
      (!large || isBot);
    const commandsHere = p && !hidden && !assigned ? commands(p, isSelf) : [];
    const participantId = p?.accountId;
    const lent =
      p && table.isHost && !isSelf && !hidden ? loans.get(p.id) : null;
    const menu = commandsHere.length > 0 && p;
    const menuLabel = "Actions for " + name;
    const content = (
      <>
        <span
          className={s.seal}
          data-bot={!hidden && isBot}
          data-basic={!hidden && isBot && !isAdvancedBotTier(p?.aiTier)}
        >
          {hidden ? (
            <CircleUserRound
              className={s.mask}
              size={Math.round(diameter * 0.355)}
              strokeWidth={1.1}
            />
          ) : p ? (
            <TableSeatAvatar
              accountId={p.accountId}
              isBot={isBot}
              aiTier={p.aiTier}
              diameter={diameter}
              interactive3D="preview"
            />
          ) : (
            <span className={s.emptySeal}>
              {add && (checking || canAddAnyBot) && <Plus size={21} />}
            </span>
          )}
        </span>
        <span className={s.name} title={name}>
          {host && !hidden && (
            <Crown size={16} className={s.host} aria-label="Host" />
          )}
          <span>{name}</span>
        </span>
        {role && !hidden && <span className={s.role}>{role}</span>}
        <span
          className={s.status}
          data-warning={!!missing || (add && !checking && !canAddAnyBot)}
          data-ready={!!ready}
        >
          {ready && <Check size={15} aria-label="Ready" />}
          {status}
        </span>
        {!missing && lent && lent.length > 0 && (
          <span className={s.loan}>
            {lent.length === 1
              ? "Lent deck · " + lent[0]
              : lent.length + " lent decks"}
          </span>
        )}
      </>
    );
    return (
      <div
        key={p?.id ?? index}
        className={s.person}
        data-self={isSelf}
        data-found={selection?.found === p?.id && !!p}
        data-seat={index}
      >
        {add ? (
          <button
            type="button"
            className={s.seatButton}
            disabled={locked || checking || !canAddAnyBot}
            aria-label={
              !canAddAnyBot
                ? "Bots cooling down until tomorrow"
                : "Add " +
                  (advanced ? "Advanced" : "Basic") +
                  " Bot to seat " +
                  (index + 1)
            }
            onClick={() =>
              canAddAnyBot &&
              onAdd(index, advanced ? "advanced" : "normal", team)
            }
          >
            {content}
          </button>
        ) : menu && isBot ? (
          <ActionMenu
            className={s.seatMenu}
            label={menuLabel}
            commands={commandsHere}
            disabled={locked && !allowLoanRetry}
            onCommand={(cmd) => onCommand(menu, cmd)}
            trigger={
              <button
                type="button"
                className={s.seatButton}
                aria-label={name + ", " + status + ", actions"}
              >
                {content}
                <span className={s.ellipsis}>
                  <EllipsisVertical size={16} />
                </span>
              </button>
            }
          />
        ) : participantId && !hidden && !isBot ? (
          <button
            type="button"
            aria-label={"View " + (isSelf ? "your" : name + "’s") + " profile"}
            aria-haspopup="dialog"
            className={s.seatButton}
            onClick={() => onProfile(participantId)}
          >
            {content}
          </button>
        ) : (
          content
        )}
        {chooseTeams && p && !hidden && (
          table.isHost || isSelf ? (
            <div className={s.teamChoice}>
              <SelectMenu
                label={`Team for seat ${index + 1}, ${name}`}
                size="compact"
                variant="toolbar"
                value={p.teamRef ?? ""}
                placeholder="Team"
                options={teamOptions}
                disabled={locked || assigned}
                onValueChange={(next) => onJoin(p.id, next)}
              />
            </div>
          ) : (
            <span className={s.role}>{teamOptions.find((t) => t.value === p.teamRef)?.label}</span>
          )
        )}
        {menu && !isBot && (
          <ActionMenu
            className={s.seatMenu}
            label={menuLabel}
            disabled={locked}
            commands={commandsHere}
            onCommand={(cmd) => onCommand(menu, cmd)}
            trigger={
              <button
                type="button"
                className={s.ellipsis}
                aria-label={menuLabel}
              >
                <EllipsisVertical size={16} />
              </button>
            }
          />
        )}
      </div>
    );
  }
  function teams() {
    const arch = table.tableProfileKey === "archenemy";
    const slots = group.seats.filter((s) => !s.player);
    const keys = arch ? ["archenemy", "allies"] : ["team_a", "team_b"];
    let offset = 0;
    return (
      <div className={s.teams}>
        {keys.map((key, i) => {
          const capacity = arch
            ? i === 0
              ? 1
              : table.targetSeats - 1
            : Math.ceil(table.targetSeats / 2);
          const members = group.seats.filter(
            ({ player }) =>
              player &&
              (arch
                ? (player.teamRef === "archenemy") === !i
                : (player.teamRef === "team_b") === (i === 1)),
          );
          const emperorMode = table.tableProfileKey === "emperor";
          const leader = emperorMode
            ? members.find(({ player }) => player?.isEmperor) ?? members[1]
            : undefined;
          if (leader) {
            members.splice(members.indexOf(leader), 1);
            members.splice(1, 0, leader);
          }
          const vacancies = slots.slice(
            offset,
            offset + Math.max(0, capacity - members.length),
          );
          offset += vacancies.length;
          return (
            <div className={s.team} key={key}>
              <div className={s.teamHeader}>
                {arch
                  ? i === 0
                    ? "Archenemy"
                    : "Allies"
                  : i === 0
                    ? "Team A"
                    : "Team B"}{" "}
                · {members.length} / {capacity}
                {self &&
                  !members.some((s) => s.player === self) &&
                  vacancies.length > 0 && (
                    <ActionButton
                      treatment="compact-form"
                      disabled={locked}
                      onClick={() => onJoin(self.id, key)}
                    >
                      Join
                    </ActionButton>
                  )}
              </div>
              <div className={s.players}>
                {[...members, ...vacancies].map((slot, n) =>
                  renderSeat(slot, n, key, emperorMode && slot.player
                    ? slot === leader ? "Emperor" : "General"
                    : undefined),
                )}
              </div>
            </div>
          );
        })}
      </div>
    );
  }
  return (
    <>
      <section
        className={s.lineup}
        data-dense={dense}
        data-large={large}
        data-assigned={assigned}
        data-small={table.targetSeats <= 4}
        data-compact={compact}
        aria-label={assigned ? "Draft pods" : "Table seats"}
      >
        {pages.length > 1 && (
          <nav
            className={s.navigator}
            aria-label={assigned ? "Draft pods" : "Seat ranges"}
          >
            <div
              className={s.stepper}
              ref={stepper}
              onBlur={(e) => {
                if (
                  e.relatedTarget &&
                  !e.currentTarget.contains(e.relatedTarget)
                )
                  setPicker(false);
              }}
            >
              <button
                type="button"
                aria-label="Previous group"
                disabled={page === 0}
                onClick={() => jump(page - 1)}
              >
                <ChevronLeft size={18} />
              </button>
              <button
                type="button"
                ref={toggle}
                aria-expanded={picker}
                onClick={() => setPicker(!picker)}
              >
                {group.label}
                <ChevronDown size={14} />
              </button>
              <button
                type="button"
                aria-label="Next group"
                disabled={page === pages.length - 1}
                onClick={() => jump(page + 1)}
              >
                <ChevronRight size={18} />
              </button>
              {picker && (
                <div className={s.ranges}>
                  {pages.map((g, i) => {
                    const count = g.seats.filter(
                      (seat) => seat.player || seat.anonymous,
                    ).length;
                    return (
                      <button
                        type="button"
                        key={g.label}
                        aria-current={page === i}
                        onClick={() => jump(i)}
                      >
                        {assigned ? g.label.split(" of ")[0] : g.label.slice(6)}
                        <small>
                          {i === home && self
                            ? assigned
                              ? "Your pod"
                              : "Your seat"
                            : count + " players"}
                        </small>
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
            {self && (
              <button
                type="button"
                className={s.home}
                disabled={page === home}
                onClick={() => jump(home)}
              >
                {page === home && <Check size={15} />}
                {page === home
                  ? assigned
                    ? "Your pod"
                    : "Your seat"
                  : assigned
                    ? "Back to pod " + (home + 1)
                    : "Back to seat " + (self.seatIndex + 1)}
              </button>
            )}
          </nav>
        )}
        {assigned && blind && <h2 className={s.navigator}>Your draft pod</h2>}
        {chooseTeams && (
          <div className={s.teamHint} data-warning={!!issue} role="status">
            {issue ?? (table.tableProfileKey === "alternating_teams"
              ? "Equal teams sit in alternating order. Attack either neighbor."
              : "Teammates sit together and can see each other’s hands. Everyone takes their own turn.")}
          </div>
        )}
        {teamMode ? (
          teams()
        ) : (
          <div className={s.players}>
            {group.seats.map((slot, i) => renderSeat(slot, i))}
          </div>
        )}
      </section>
      {searchOpen && !blind && (
        <aside className={s.panel} data-search="true" aria-label="Find player">
          <header className={s.panelHeader}>
            <h2>Find player</h2>
            <button
              type="button"
              aria-label="Close panel"
              onClick={closeSearch}
            >
              <X size={18} />
            </button>
          </header>
          <TextField
            autoFocus
            hideLabel
            label="Player name"
            type="search"
            placeholder="Player name…"
            className={s.searchField}
            value={query}
            onValueChange={setQuery}
            onKeyDown={(e) => {
              if (e.key === "Enter" && results[0])
                find(results[0].i, results[0].player);
            }}
          />
          <div className={s.results}>
            {!results.length && (
              <EmptyState title="No players found" treatment="quiet" />
            )}
            {results.map(({ player: p, i }) => (
              <button type="button" key={p.id} onClick={() => find(i, p)}>
                <TableSeatAvatar
                  accountId={p.accountId}
                  isBot={p.controllerKind === "ai"}
                  aiTier={p.aiTier}
                  diameter={44}
                />
                {p.username}
                <small>
                  {assigned
                    ? pages[i]?.label.split(" of ")[0]
                    : "Seat " + (p.seatIndex + 1)}
                </small>
                <ChevronRight size={14} />
              </button>
            ))}
          </div>
        </aside>
      )}
    </>
  );
}
