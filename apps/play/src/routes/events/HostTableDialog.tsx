import { useEffect, useMemo, useState, type FormEvent, type ReactElement } from "react";
import type {
  EventCardSource,
  EventLimitedOwnership,
  EventPackFundingMode,
  EventPlayMode,
  EventTournamentStructure,
  EventVisibility,
} from "@spellwake/application-contracts";
import {
  ActionButton,
  Dialog,
  SelectMenu,
  SettingSwitch,
  TextField,
  type SelectOption,
} from "@spellwake/ui";
import * as s from "./tables.css";

export interface TableProfileOption {
  id: string;
  key: string;
  minSeats: number;
  maxSeats: number;
}

export interface FormatOption {
  id: string;
  name: string;
}

export interface HostTablePayload {
  playMode: EventPlayMode;
  title: string;
  cardSource: EventCardSource;
  tournamentStructure: EventTournamentStructure;
  tableProfileRevisionId: string;
  formatId?: string;
  commanderBracket?: number;
  limitedOwnership?: EventLimitedOwnership;
  packFundingMode?: EventPackFundingMode;
  packMixLabel?: string;
  targetSeats: number;
  totalRounds: number;
  visibility: EventVisibility;
  allowAiBots: boolean;
  allowCustomCards: boolean;
  shareHostDecks: boolean;
  planechaseEnabled: boolean;
  conspiracyEnabled: boolean;
  rangeOfInfluence?: number;
  prizeFeePerPlayerCoins: number;
}

const CARD_SOURCE_OPTIONS: readonly SelectOption[] = [
  { value: "constructed", label: "Constructed" },
  { value: "booster_draft", label: "Booster Draft" },
  { value: "sealed_deck", label: "Sealed Deck" },
  { value: "prerelease_sealed", label: "Prerelease Sealed" },
  { value: "cube_draft", label: "Cube Draft" },
  { value: "cube_sealed", label: "Cube Sealed" },
];

const STRUCTURE_OPTIONS: readonly SelectOption[] = [
  { value: "single_match", label: "Single Match" },
  { value: "swiss", label: "Swiss" },
  { value: "single_elimination", label: "Single Elimination" },
  { value: "round_robin", label: "Round Robin" },
  { value: "multiplayer_pods", label: "Multiplayer Pod" },
];

const VISIBILITY_OPTIONS: readonly SelectOption[] = [
  { value: "open", label: "Open to all" },
  { value: "friends_only", label: "Friends only" },
  { value: "invite_only", label: "Invite only" },
];

const BRACKET_OPTIONS: readonly SelectOption[] = [
  { value: "none", label: "Any bracket" },
  { value: "1", label: "Bracket 1 (Exhibition)" },
  { value: "2", label: "Bracket 2 (Core)" },
  { value: "3", label: "Bracket 3 (Upgraded)" },
  { value: "4", label: "Bracket 4 (Optimized)" },
  { value: "5", label: "Bracket 5 (cEDH)" },
];

const ROI_OPTIONS: readonly SelectOption[] = [
  { value: "none", label: "Off (Global)" },
  { value: "1", label: "Range 1" },
  { value: "2", label: "Range 2" },
  { value: "3", label: "Range 3" },
];

const ROUND_OPTIONS: readonly SelectOption[] = [
  { value: "1", label: "1 round" },
  { value: "2", label: "2 rounds" },
  { value: "3", label: "3 rounds" },
  { value: "4", label: "4 rounds" },
  { value: "5", label: "5 rounds" },
  { value: "6", label: "6 rounds" },
];

const OWNERSHIP_OPTIONS: readonly SelectOption[] = [
  { value: "keeper", label: "Keeper (Keep cards)" },
  { value: "host_keeps_all", label: "Host keeps all" },
];

const FUNDING_OPTIONS: readonly SelectOption[] = [
  { value: "player_funded", label: "Each player provides" },
  { value: "host_funded", label: "Host funds all packs" },
];

function profileLabel(key: string): string {
  switch (key) {
    case "duel_1v1":
      return "1v1 Duel";
    case "commander_ffa":
      return "Commander Pod (4)";
    case "free_for_all":
      return "Free-for-All (3–6)";
    case "two_headed_giant":
      return "Two-Headed Giant (4)";
    case "kingdoms":
      return "Kingdoms (5–6)";
    case "emperor":
      return "Emperor (3v3)";
    case "archenemy":
      return "Archenemy (1v3)";
    default:
      return key
        .replace(/_/g, " ")
        .replace(/\b\w/g, (c) => c.toUpperCase());
  }
}

function seatOptionsForProfile(key: string | undefined): SelectOption[] {
  switch (key) {
    case "kingdoms":
      return [
        { value: "5", label: "5 seats" },
        { value: "6", label: "6 seats" },
      ];
    case "emperor":
      return [{ value: "6", label: "6 seats (3v3)" }];
    case "archenemy":
      return [{ value: "4", label: "4 seats (1v3)" }];
    case "two_headed_giant":
      return [
        { value: "4", label: "4 seats (2v2)" },
        { value: "8", label: "8 seats (4 teams)" },
      ];
    case "free_for_all":
      return [
        { value: "3", label: "3 seats" },
        { value: "4", label: "4 seats" },
        { value: "5", label: "5 seats" },
        { value: "6", label: "6 seats" },
      ];
    case "commander_ffa":
      return [
        { value: "4", label: "4 seats" },
        { value: "8", label: "8 seats" },
      ];
    default:
      return [
        { value: "2", label: "2 seats" },
        { value: "4", label: "4 seats" },
        { value: "6", label: "6 seats" },
        { value: "8", label: "8 seats" },
      ];
  }
}

function profileSupportsRoi(key: string | undefined): boolean {
  return (
    key === "commander_ffa" ||
    key === "free_for_all" ||
    key === "kingdoms" ||
    key === "emperor"
  );
}

export function HostTableDialog({
  open,
  mode,
  profiles,
  formats,
  submitting,
  onClose,
  onSubmit,
}: {
  open: boolean;
  mode: EventPlayMode;
  profiles: readonly TableProfileOption[];
  formats: readonly FormatOption[];
  submitting: boolean;
  onClose: () => void;
  onSubmit: (payload: HostTablePayload) => void;
}): ReactElement {
  const defaultProfileId = profiles[0]?.id ?? "";
  const defaultFormatId = formats[0]?.id ?? "";

  const [title, setTitle] = useState("");
  const [hasCustomTitle, setHasCustomTitle] = useState(false);
  const [cardSource, setCardSource] = useState<EventCardSource>("constructed");
  const [profileId, setProfileId] = useState(defaultProfileId);
  const [formatId, setFormatId] = useState(defaultFormatId);
  const [commanderBracket, setCommanderBracket] = useState("none");
  const [structure, setStructure] =
    useState<EventTournamentStructure>("single_match");
  const [seats, setSeats] = useState("2");
  const [rounds, setRounds] = useState("3");
  const [visibility, setVisibility] = useState<EventVisibility>("open");
  const [packMixLabel, setPackMixLabel] = useState("");
  const [limitedOwnership, setLimitedOwnership] =
    useState<EventLimitedOwnership>(mode === "collection" ? "keeper" : "open_free");
  const [packFundingMode, setPackFundingMode] =
    useState<EventPackFundingMode>("player_funded");
  const [planechaseEnabled, setPlanechaseEnabled] = useState(false);
  const [conspiracyEnabled, setConspiracyEnabled] = useState(false);
  const [rangeOfInfluence, setRangeOfInfluence] = useState("none");
  const [allowAiBots, setAllowAiBots] = useState(true);
  const [allowCustomCards, setAllowCustomCards] = useState(false);
  const [shareHostDecks, setShareHostDecks] = useState(false);
  const [prizeFee, setPrizeFee] = useState("0");

  useEffect(() => {
    if (!open) return;
    if (!profileId && profiles[0]) setProfileId(profiles[0].id);
    if (!formatId && formats[0]) setFormatId(formats[0].id);
  }, [open, profiles, formats, profileId, formatId]);

  const selectedProfile = profiles.find((p) => p.id === (profileId || defaultProfileId));
  const selectedFormat = formats.find((f) => f.id === (formatId || defaultFormatId));
  const isConstructed = cardSource === "constructed";
  const isLimitedPack =
    cardSource === "booster_draft" ||
    cardSource === "sealed_deck" ||
    cardSource === "prerelease_sealed";
  const isCommanderFormat = Boolean(
    isConstructed &&
      selectedFormat &&
      /\bcommander\b/i.test(selectedFormat.name) &&
      !/\bduel\b/i.test(selectedFormat.name),
  );
  const isMultiRoundStructure =
    structure === "swiss" ||
    structure === "single_elimination" ||
    structure === "round_robin";
  const showRoi =
    profileSupportsRoi(selectedProfile?.key) && Number(seats) >= 4;

  const seatOptions = useMemo(
    () => seatOptionsForProfile(selectedProfile?.key),
    [selectedProfile?.key],
  );

  const profileOptions = useMemo<SelectOption[]>(
    () =>
      profiles.map((p) => ({
        value: p.id,
        label: profileLabel(p.key),
      })),
    [profiles],
  );

  const formatOptions = useMemo<SelectOption[]>(
    () =>
      formats.map((f) => ({
        value: f.id,
        label: f.name,
      })),
    [formats],
  );

  const suggestedTitle = useMemo(() => {
    const sourceLabel =
      cardSource === "booster_draft"
        ? "Booster Draft"
        : cardSource === "sealed_deck"
          ? "Sealed"
          : cardSource === "prerelease_sealed"
            ? "Prerelease Sealed"
            : cardSource === "cube_draft"
              ? "Cube Draft"
              : cardSource === "cube_sealed"
                ? "Cube Sealed"
                : (selectedFormat?.name ?? "Constructed");
    const styleSuffix =
      selectedProfile?.key === "two_headed_giant"
        ? "2HG"
        : selectedProfile?.key === "commander_ffa"
          ? "Pod"
          : selectedProfile?.key === "free_for_all"
            ? "FFA"
            : selectedProfile?.key === "kingdoms"
              ? "Kingdoms"
              : selectedProfile?.key === "emperor"
                ? "Emperor"
                : selectedProfile?.key === "archenemy"
                  ? "Archenemy"
                  : null;
    const structureSuffix =
      structure === "swiss"
        ? `${rounds}-Round Swiss`
        : structure === "single_elimination"
          ? "Elimination"
          : structure === "round_robin"
            ? "Round Robin"
            : null;
    const parts: string[] = [];
    if (isLimitedPack && packMixLabel.trim()) {
      parts.push(packMixLabel.trim());
    }
    parts.push(sourceLabel);
    if (isCommanderFormat && commanderBracket !== "none") {
      parts.push(`Bracket ${commanderBracket}`);
    }
    if (
      styleSuffix &&
      !sourceLabel.toLowerCase().includes(styleSuffix.toLowerCase())
    ) {
      parts.push(styleSuffix);
    }
    if (planechaseEnabled) parts.push("Planechase");
    if (conspiracyEnabled) parts.push("Conspiracy");
    if (structureSuffix) parts.push(structureSuffix);

    const joined = parts.join(" · ");
    if (!isConstructed && Number(seats) >= 4 && !packMixLabel.trim()) {
      return `${seats}-Player ${joined}`.slice(0, 64);
    }
    return joined.slice(0, 64);
  }, [
    cardSource,
    commanderBracket,
    conspiracyEnabled,
    isCommanderFormat,
    isConstructed,
    isLimitedPack,
    packMixLabel,
    planechaseEnabled,
    rounds,
    seats,
    selectedFormat?.name,
    selectedProfile?.key,
    structure,
  ]);

  useEffect(() => {
    if (!open || hasCustomTitle) return;
    setTitle(suggestedTitle);
  }, [open, hasCustomTitle, suggestedTitle]);

  function handleProfileChange(nextId: string) {
    setProfileId(nextId);
    const prof = profiles.find((p) => p.id === nextId);
    if (!prof) return;
    const nextSeatOpts = seatOptionsForProfile(prof.key);
    const currentValid = nextSeatOpts.some((opt) => opt.value === seats);
    if (!currentValid && nextSeatOpts[0]) {
      setSeats(nextSeatOpts[0].value);
    }
    if (prof.key === "commander_ffa" || prof.key === "free_for_all") {
      setStructure("multiplayer_pods");
    } else if (
      prof.key === "kingdoms" ||
      prof.key === "emperor" ||
      prof.key === "archenemy"
    ) {
      setStructure("single_match");
      if (prof.key === "emperor") setRangeOfInfluence("1");
    }
  }

  function handleSubmit(event: FormEvent) {
    event.preventDefault();
    const trimmedTitle =
      title.trim() ||
      suggestedTitle ||
      `${mode === "open" ? "Open" : "Collection"} Table`;
    const resolvedProfileId = profileId || defaultProfileId;
    if (!resolvedProfileId) return;

    const seatCount = Math.max(
      selectedProfile?.minSeats ?? 2,
      Number(seats) || 2,
    );
    const totalRounds = isMultiRoundStructure
      ? Math.max(1, Math.min(16, Number(rounds) || 3))
      : 1;
    const parsedBracket =
      isCommanderFormat && commanderBracket !== "none"
        ? Number(commanderBracket)
        : undefined;
    const parsedRoi =
      showRoi && rangeOfInfluence !== "none"
        ? Number(rangeOfInfluence)
        : undefined;
    const trimmedMix = isLimitedPack ? packMixLabel.trim() : "";

    onSubmit({
      playMode: mode,
      title: trimmedTitle,
      cardSource,
      tournamentStructure: structure,
      tableProfileRevisionId: resolvedProfileId,
      ...(isConstructed && (formatId || defaultFormatId)
        ? { formatId: formatId || defaultFormatId }
        : {}),
      ...(parsedBracket !== undefined ? { commanderBracket: parsedBracket } : {}),
      ...(isLimitedPack
        ? {
            limitedOwnership: mode === "collection" ? limitedOwnership : "open_free",
            packFundingMode: mode === "collection" ? packFundingMode : "none",
          }
        : {}),
      ...(trimmedMix ? { packMixLabel: trimmedMix } : {}),
      targetSeats: seatCount,
      totalRounds,
      visibility,
      allowAiBots,
      allowCustomCards: mode === "open" ? allowCustomCards : false,
      shareHostDecks: mode === "open" ? shareHostDecks : false,
      planechaseEnabled,
      conspiracyEnabled,
      ...(parsedRoi !== undefined ? { rangeOfInfluence: parsedRoi } : {}),
      prizeFeePerPlayerCoins:
        mode === "collection" ? Math.max(0, Math.floor(Number(prizeFee) || 0)) : 0,
    });
  }

  return (
    <Dialog open={open} title="Host table" onClose={onClose}>
      <form className={s.dialogForm} onSubmit={handleSubmit}>
        <TextField
          label="Table name"
          placeholder={suggestedTitle}
          value={title}
          onValueChange={(next) => {
            setTitle(next);
            setHasCustomTitle(next.trim().length > 0 && next !== suggestedTitle);
          }}
          maxLength={64}
        />

        <div className={s.formRowTwo}>
          <SelectMenu
            label="Card source"
            value={cardSource}
            options={CARD_SOURCE_OPTIONS}
            onValueChange={(v) => setCardSource(v as EventCardSource)}
          />
          {profileOptions.length > 0 && (
            <SelectMenu
              label="Table style"
              value={profileId || defaultProfileId}
              options={profileOptions}
              onValueChange={handleProfileChange}
            />
          )}
        </div>

        <div className={s.formRowTwo}>
          {isConstructed && formatOptions.length > 0 && (
            <SelectMenu
              label="Format"
              value={formatId || defaultFormatId}
              options={formatOptions}
              onValueChange={setFormatId}
            />
          )}
          {isCommanderFormat && (
            <SelectMenu
              label="Commander bracket"
              value={commanderBracket}
              options={BRACKET_OPTIONS}
              onValueChange={setCommanderBracket}
            />
          )}
          <SelectMenu
            label="Structure"
            value={structure}
            options={STRUCTURE_OPTIONS}
            onValueChange={(v) => setStructure(v as EventTournamentStructure)}
          />
          <SelectMenu
            label="Seats"
            value={seats}
            options={seatOptions}
            onValueChange={setSeats}
          />
          {isMultiRoundStructure && (
            <SelectMenu
              label="Rounds"
              value={rounds}
              options={ROUND_OPTIONS}
              onValueChange={setRounds}
            />
          )}
          <SelectMenu
            label="Visibility"
            value={visibility}
            options={VISIBILITY_OPTIONS}
            onValueChange={(v) => setVisibility(v as EventVisibility)}
          />
          {showRoi && (
            <SelectMenu
              label="Range of influence"
              value={rangeOfInfluence}
              options={ROI_OPTIONS}
              onValueChange={setRangeOfInfluence}
            />
          )}
        </div>

        {isLimitedPack && (
          <>
            <TextField
              label="Packs / Set mix"
              placeholder="e.g. Foundations, Kaladesh, or Unfinity · Unglued · Unhinged"
              value={packMixLabel}
              onValueChange={setPackMixLabel}
              maxLength={80}
            />
            {mode === "collection" && (
              <div className={s.formRowTwo}>
                <SelectMenu
                  label="Card ownership"
                  value={limitedOwnership === "open_free" ? "keeper" : limitedOwnership}
                  options={OWNERSHIP_OPTIONS}
                  onValueChange={(v) => setLimitedOwnership(v as EventLimitedOwnership)}
                />
                <SelectMenu
                  label="Pack funding"
                  value={packFundingMode === "none" ? "player_funded" : packFundingMode}
                  options={FUNDING_OPTIONS}
                  onValueChange={(v) => setPackFundingMode(v as EventPackFundingMode)}
                />
              </div>
            )}
          </>
        )}

        {mode === "collection" && (
          <TextField
            label="Entry prize fee (Coins)"
            type="number"
            min={0}
            value={prizeFee}
            onValueChange={setPrizeFee}
            hint="Optional per-player coin entry pooled into prizes. Lobbies auto-close after 30 minutes."
          />
        )}

        <div className={s.ledger}>
          <div className={s.ledgerRow}>
            <span className={s.ledgerKey}>Planechase</span>
            <SettingSwitch
              label="Planechase"
              checked={planechaseEnabled}
              onCheckedChange={setPlanechaseEnabled}
            />
          </div>
          <div className={s.ledgerRow}>
            <span className={s.ledgerKey}>Conspiracy</span>
            <SettingSwitch
              label="Conspiracy"
              checked={conspiracyEnabled}
              onCheckedChange={setConspiracyEnabled}
            />
          </div>
          <div className={s.ledgerRow}>
            <span className={s.ledgerKey}>Allow AI bot seats</span>
            <SettingSwitch
              label="Allow AI bot seats"
              checked={allowAiBots}
              onCheckedChange={setAllowAiBots}
            />
          </div>
          {mode === "open" && (
            <>
              <div className={s.ledgerRow}>
                <span className={s.ledgerKey}>Allow custom cards</span>
                <SettingSwitch
                  label="Allow custom cards"
                  checked={allowCustomCards}
                  onCheckedChange={setAllowCustomCards}
                />
              </div>
              <div className={s.ledgerRow}>
                <span className={s.ledgerKey}>Share host decks</span>
                <SettingSwitch
                  label="Share host decks"
                  checked={shareHostDecks}
                  onCheckedChange={setShareHostDecks}
                />
              </div>
            </>
          )}
        </div>

        <div className={s.formFooter}>
          <ActionButton
            treatment="form"
            onClick={onClose}
            disabled={submitting}
          >
            Cancel
          </ActionButton>
          <ActionButton
            type="submit"
            emphasis="primary"
            treatment="form"
            pending={submitting}
            disabled={!defaultProfileId}
          >
            Create table
          </ActionButton>
        </div>
      </form>
    </Dialog>
  );
}
