import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useStore } from "jotai";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  addAiErrorsSchema,
  bootstrapAckSchema,
  bootstrapDispositionSchema,
  bootstrapErrorsSchema,
  bootstrapRequestSchema,
  commandAckSchema,
  configureRoomSchema,
  forceStartDispositionSchema,
  forceStartErrorsSchema,
  readyRoomDispositionSchema,
  readyRoomErrorsSchema,
  removeAiDispositionSchema,
  removeAiErrorsSchema,
  revisionRequestSchema,
  roomCommandDispositionSchema,
  roomCommandErrorsSchema,
  roomCommandSchema,
  roomConfigurationAckSchema,
  roomConfigurationDispositionSchema,
  roomConfigurationErrorsSchema,
  setAiDeckDispositionSchema,
  setAiDeckErrorsSchema,
  setAiDeckRequestSchema,
  setAiTierDispositionSchema,
  setAiTierErrorsSchema,
  setAiTierRequestSchema,
  unreadyDispositionSchema,
  unreadyErrorsSchema,
  addAiDispositionSchema,
  cardArtProfileSchema,
  type LimitedDraftState,
  type RoomCommand,
} from "@spellwake/application-contracts";
import { DEFAULT_APPEARANCE } from "@spellwake/deck-box";
import {
  resolvePortraitSealId,
  type PortraitSealId,
} from "@spellwake/rank-emblem/spec";
import { isTauri } from "@tauri-apps/api/core";
import { z } from "zod";
import type { Portrait } from "../account/account-sources";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer, useDeckLibrary, useOwnProfile } from "../data/account";
import { useDeckFormats } from "../data/deck-commands";
import { isConstructedFormat } from "../data/formats";
import { scryfallImage } from "../data/scryfall-images";
import { inviteAddress } from "../data/room-invite";
import type { IntentDisposition } from "../data/intent-journal";
import {
  failed,
  succeeded,
  type Outcome,
  type PlayMode,
} from "../decks/deck-sources";
import { useInventoryGap } from "../collection/connected-inventory";
import { inviteCandidates, inviteRefusal } from "./invite-players";
import { readyDisposition, readySeat } from "./ready-room";
import {
  MATCH_LABEL,
  RANDOM_DECK,
  type Departure,
  type LobbyDeck,
  type LobbyLimitedDraft,
  type LobbyRules,
  type LobbySeat,
  type LobbySource,
  type Phase,
} from "./lobby-sources";
import {
  runRoomAction,
  type RoomActionKind,
  type RoomOutcome,
} from "./room-intents";

const POLL_MS = 2000;
const READ_ATTEMPTS = 3;
const COULDNT = "Couldn’t change the lobby.";
const UNCONFIRMED = "Couldn’t confirm the change.";
const COULDNT_LINK = "Couldn’t make an invite link.";
type Errors = Record<string, string>;
const asErrors = (schema: z.ZodType) => schema as z.ZodType<Errors>;
const asDisposition = (schema: z.ZodType) =>
  schema as z.ZodType<IntentDisposition<Errors>>;

/** Table rules by their profile key, as written for people. */
const PROFILE_NAMES: Record<string, string> = {
  free_for_all: "Free-for-All",
  "free-for-all": "Free-for-All",
  two_headed_giant: "Two-Headed Giant",
  "two-headed-giant": "Two-Headed Giant",
  emperor: "Emperor",
};
const profileName = (key: string): string =>
  PROFILE_NAMES[key] ??
  key
    .split(/[_-]+/)
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join(" ");
/** Why a refused action was refused, said briefly. */
function refusal(errors: Errors): string {
  if ("aiQuota" in errors)
    return "You’ve used all your Advanced Bot games for today.";
  if ("basicAiQuota" in errors)
    return "Basic Bots are cooling down. Try again tomorrow.";
  if ("match" in errors)
    return "Finish your active match before starting another.";
  if ("revision" in errors) return "The lobby changed. Try again.";
  if ("deck" in errors || "decks" in errors)
    return "Choose a deck for this format.";
  if ("capacity" in errors) return "The lobby is full.";
  if ("account" in errors) return "This account can’t do that now.";
  return COULDNT;
}

/**
 * The account's friend-game lobby. The room is read every two seconds; each
 * action is one journaled command against the revision the screen last read,
 * so a stale action is refused rather than applied to a changed room. The
 * server cannot set AI difficulty, give an AI a chosen deck or change a room's
 * format, so those controls are left out. A friend joins by name, from the
 * update the invitation sends them, or through the host's invitation link:
 * opening it takes a seat with the invitation it carries before the room is read.
 */
export function useConnectedLobby(
  mode: PlayMode,
  roomId: string | null,
  deckId: string | null,
  onRoom: (roomId: string) => void,
  onLeave: () => void,
  onStarted: () => void,
  /** The invitation the address carried, and what to do once it has been used. */
  invitation: { token: string; onUsed: () => void } | null = null,
): LobbySource {
  const gap = useInventoryGap();
  const { state, services, isCurrentSession } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const store = useStore();
  const queries = useQueryClient();
  const library = useDeckLibrary();
  const formats = useDeckFormats();
  const ownProfile = useOwnProfile();
  const [notice, setNotice] = useState<string | null>(null);
  const [departure, setDeparture] = useState<Departure | null>(null);
  const [isStarting, setIsStarting] = useState<
    "starting" | "unconfirmed" | null
  >(null);
  const [createFailed, setCreateFailed] = useState(false);
  /** An invitation is used before the room is read: only a member may read it. */
  const [admission, setAdmission] = useState<
    "pending" | "admitted" | "full" | "unavailable"
  >(invitation ? "pending" : "admitted");
  const inviteLinks = useRef(new Map<string, string>());
  /** The names the Invite players search last showed, by account. */
  const invitable = useRef(new Map<string, string>());
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = library;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage) void fetchNextPage();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage]);
  useEffect(() => {
    if (formats.hasNextPage && !formats.isFetchingNextPage)
      void formats.fetchNextPage();
  }, [formats]);

  const ownDecks = useMemo(
    () =>
      (library.data?.pages ?? [])
        .flatMap((page) => page.items)
        .filter((deck) => deck.mode === mode),
    [library.data, mode],
  );
  const formatNames = useMemo(
    () =>
      new Map(
        (formats.data?.pages ?? []).flatMap((page) =>
          page.items.map((format) => [format.id, format.name] as const),
        ),
      ),
    [formats.data],
  );

  /** The API, for a command's send and lookup; they only run once signed in. */
  const api = useCallback(() => {
    if (!services) throw new Error("Sign in to play.");
    return services.api;
  }, [services]);
  const bearer = useCallback(async () => {
    if (!owner || !services) throw new Error("Sign in to play.");
    return ownerBearer(services, owner);
  }, [owner, services]);
  const roomKey = ["room", owner?.accountId, owner?.sessionId, roomId];
  const detail = useQuery({
    queryKey: roomKey,
    enabled: !!owner && !!services && !!roomId && admission === "admitted",
    refetchInterval: POLL_MS,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !roomId) throw new Error("No room.");
      const result = await services.api.roomDetail(
        await bearer(),
        owner.accountId,
        roomId,
        signal,
      );
      if (result.status === "fail") return null;
      if (result.status !== "success") throw new Error("Room unavailable.");
      return result.data;
    },
  });
  const profiles = useQuery({
    queryKey: ["table-profiles", owner?.accountId, owner?.sessionId],
    enabled: !!owner && !!services,
    staleTime: Infinity,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Sign in to play.");
      const result = await services.api.tableProfiles(
        await bearer(),
        owner.accountId,
        signal,
      );
      if (result.status !== "success") throw new Error("Rules unavailable.");
      return result.data.items;
    },
  });
  const room = detail.data?.room ?? null;
  const isHost = !!room && room.hostId === owner?.accountId;
  const enriched = useQuery({
    queryKey: ["room-enriched", owner?.accountId, roomId, room?.revision],
    enabled: !!owner && !!services && !!roomId && admission === "admitted",
    refetchInterval: POLL_MS,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !roomId) return null;
      const result = await services.api.roomEnrichedDetail(
        await bearer(),
        roomId,
        signal,
      );
      return result.status === "success" ? result.data : null;
    },
  });
  const enrichedSlotById = useMemo(
    () =>
      new Map(
        (enriched.data?.slots ?? []).map((slot) => [slot.slotId, slot] as const),
      ),
    [enriched.data?.slots],
  );
  const slotArtIds = useMemo(() => {
    const ids = new Set<string>();
    for (const s of enriched.data?.slots ?? []) {
      const parsed = cardArtProfileSchema.safeParse(s.cardArtProfile);
      if (parsed.success) ids.add(parsed.data.printingId);
    }
    return [...ids].sort();
  }, [enriched.data?.slots]);
  const slotArtMeta = useQuery({
    queryKey: ["lobby-seat-art", owner?.accountId, slotArtIds.join(",")],
    enabled: !!owner && !!services && slotArtIds.length > 0,
    staleTime: 10 * 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return new Map<string, string>();
      const res = await services.api.cardMetadata(
        await bearer(),
        { printingIds: slotArtIds },
        signal,
      );
      const map = new Map<string, string>();
      if (res.status === "success") {
        for (const p of res.data.printings) {
          const url = scryfallImage(p.externalPrintingRef, "art_crop") ?? p.imageUrl;
          if (url) map.set(p.printingId, url);
        }
      }
      return map;
    },
  });
  const lentDecks = useMemo(
    () =>
      enriched.data?.hostLentDecks && enriched.data.hostLentDecks.length > 0
        ? enriched.data.hostLentDecks
        : (detail.data?.hostLentDecks ?? []),
    [enriched.data, detail.data],
  );
  const configuration = useQuery({
    queryKey: ["room-configuration", owner?.accountId, roomId, room?.revision],
    enabled: !!owner && !!services && !!roomId && isHost,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !roomId) throw new Error("No room.");
      const result = await services.api.roomConfiguration(
        await bearer(),
        owner.accountId,
        roomId,
        signal,
      );
      if (result.status !== "success") throw new Error("Rules unavailable.");
      return result.data;
    },
  });
  const hasAiSeats = (detail.data?.slots.items ?? []).some(
    (slot) => slot.controllerKind === "ai",
  );
  const aiStatus = useQuery({
    queryKey: ["room-ai", owner?.accountId, roomId, room?.revision],
    enabled: !!owner && !!services && !!roomId && hasAiSeats,
    refetchInterval: POLL_MS,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !roomId) throw new Error("No room.");
      const result = await services.api.roomAiStatus(
        await bearer(),
        owner.accountId,
        roomId,
        signal,
      );
      if (result.status !== "success") return null;
      return result.data;
    },
  });
  const aiQuotaQuery = useQuery({
    queryKey: ["ai-quota", owner?.accountId],
    enabled: !!owner && !!services && isHost,
    staleTime: 30_000,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Sign in to play.");
      const result = await services.api.aiQuota(await bearer(), signal);
      if (result.status !== "success") return null;
      return result.data;
    },
  });
  const formatKeyLower = (enriched.data?.room.formatKey ?? "").toLowerCase();
  const isDraftCapableRoom =
    formatKeyLower.includes("draft") ||
    formatKeyLower.includes("cube") ||
    formatKeyLower.includes("limited");
  const limitedDraftQuery = useQuery<LimitedDraftState | null>({
    queryKey: ["room-limited-draft", owner?.accountId, roomId],
    enabled:
      !!owner &&
      !!services &&
      !!roomId &&
      admission === "admitted" &&
      isDraftCapableRoom,
    refetchInterval: (query) => (query.state.data ? POLL_MS : 10_000),
    retry: 0,
    queryFn: async ({ signal }): Promise<LimitedDraftState | null> => {
      if (!owner || !services || !roomId) return null;
      const result = await services.api.limitedDraft(
        await bearer(),
        roomId,
        signal,
      );
      return result.status === "success" ? result.data : null;
    },
  });
  const draftPrintingIds = useMemo(
    () =>
      [
        ...new Set(
          (limitedDraftQuery.data?.pack ?? []).map((item) => item.printingId),
        ),
      ].sort(),
    [limitedDraftQuery.data?.pack],
  );
  const draftCardMeta = useQuery({
    queryKey: ["room-draft-cards", owner?.accountId, draftPrintingIds],
    enabled: !!owner && !!services && draftPrintingIds.length > 0,
    staleTime: Infinity,
    retry: 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return new Map<string, { name: string; faceUrl: string | null }>();
      const token = await bearer();
      const cat = await services.api.catalogue(
        token,
        { definitionIds: [], printingIds: draftPrintingIds },
        signal,
      );
      const out = new Map<string, { name: string; faceUrl: string | null }>();
      if (cat.status !== "success") return out;
      const defIds = [
        ...new Set(cat.data.printings.map((p) => p.definitionId)),
      ];
      const namesByDef = new Map<string, string>();
      if (defIds.length > 0) {
        const defs = await services.api.catalogue(
          token,
          { definitionIds: defIds, printingIds: [] },
          signal,
        );
        if (defs.status === "success") {
          for (const card of defs.data.cards) namesByDef.set(card.id, card.name);
        }
      }
      for (const p of cat.data.printings) {
        out.set(p.id, {
          name: namesByDef.get(p.definitionId) ?? "",
          faceUrl: scryfallImage(p.externalPrintingRef, "normal"),
        });
      }
      return out;
    },
  });
  const others = (detail.data?.slots.items ?? []).flatMap((slot) =>
    slot.accountId && slot.accountId !== owner?.accountId
      ? [slot.accountId]
      : [],
  );
  const names = useQueries({
    queries: others.map((accountId) => ({
      queryKey: ["player-name", owner?.accountId, accountId],
      enabled: !!owner && !!services,
      staleTime: 60_000,
      retry: READ_ATTEMPTS - 1,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        if (!owner || !services) throw new Error("Sign in to play.");
        const result = await services.api.playerProfile(
          await bearer(),
          owner.accountId,
          accountId,
          signal,
        );
        if (result.status !== "success") throw new Error("Name unavailable.");
        return [accountId, result.data.person.username] as const;
      },
    })),
    combine: (results) =>
      new Map(results.flatMap((result) => (result.data ? [result.data] : []))),
  });

  // The search runs as its dialog's query changes, so it must not change
  // each time the room is read; who is seated is read as the search answers.
  const seated = useRef<ReadonlySet<string>>(new Set());
  useEffect(() => {
    seated.current = new Set(
      (detail.data?.slots.items ?? []).flatMap((slot) =>
        slot.accountId ? [slot.accountId] : [],
      ),
    );
  }, [detail.data]);
  /** With nothing typed, the people the host has talked with; otherwise a search by name. */
  const findPlayers = useCallback(
    async (query: string) => {
      if (!owner || !services) return null;
      const typed = query.trim();
      const token = await ownerBearer(services, owner).catch(() => null);
      if (!token) return null;
      const result = await (
        typed
          ? services.api.socialDirectory(token, owner.accountId, typed)
          : services.api.socialThreads(token, owner.accountId)
      ).catch(() => null);
      if (result?.status !== "success") return null;
      const found = inviteCandidates(result.data.items, seated.current);
      for (const person of found) invitable.current.set(person.id, person.name);
      return found;
    },
    [owner, services],
  );
  const invite = useCallback(
    async (playerId: string): Promise<Outcome> => {
      const name = invitable.current.get(playerId);
      if (!owner || !services || !roomId || !name)
        return failed(inviteRefusal({}));
      const result = await services.api
        .inviteRoomByUsername(
          await ownerBearer(services, owner),
          roomId,
          name,
          crypto.randomUUID(),
        )
        .catch(() => null);
      if (result?.status !== "success")
        return failed(
          inviteRefusal(result?.status === "fail" ? result.data : {}),
        );
      setNotice(`Invitation sent to ${name}`);
      return succeeded(undefined);
    },
    [owner, services, roomId],
  );

  /** One journaled action, settled against the room's current revision. */
  const act = useCallback(
    async <Command, Ack>(
      kind: RoomActionKind,
      target: string | null,
      spec: {
        commandSchema: z.ZodType<Command>;
        requestIdOf?: (command: Command) => string;
        ackSchema: z.ZodType<Ack>;
        errorsSchema: z.ZodType;
        dispositionSchema: z.ZodType;
        build: (() => Command) | null;
        send: (bearer: string, command: Command) => Promise<unknown>;
        lookup: (bearer: string, command: Command) => Promise<unknown>;
      },
    ) => {
      if (!owner || !services) return { state: "unknown" } as const;
      return runRoomAction<Command, Ack>({
        store,
        origin: services.api.origin,
        accountId: owner.accountId,
        kind,
        target,
        commandSchema: spec.commandSchema,
        requestIdOf:
          spec.requestIdOf ??
          ((command) => (command as { requestId: string }).requestId),
        ackSchema: spec.ackSchema,
        errorsSchema: asErrors(spec.errorsSchema),
        dispositionSchema: asDisposition(spec.dispositionSchema),
        build: spec.build,
        send: async (command) =>
          (await spec.send(await bearer(), command)) as Awaited<
            ReturnType<typeof services.api.roomCommand>
          >,
        lookup: async (command) =>
          (await spec.lookup(await bearer(), command)) as Awaited<
            ReturnType<typeof services.api.roomCommandDisposition>
          > as never,
        refresh: async () => {
          if (!isCurrentSession(owner))
            throw new Error("Your session changed. Reopen the lobby.");
          await queries.invalidateQueries({
            queryKey: ["room", owner.accountId],
          });
        },
      });
    },
    [owner, services, store, bearer, isCurrentSession, queries],
  );
  const roomCommand = useCallback(
    (
      kind: "create" | "select_deck" | "leave",
      target: string | null,
      build: (() => RoomCommand) | null,
    ) =>
      act<RoomCommand, z.infer<typeof commandAckSchema>>(kind, target, {
        commandSchema: roomCommandSchema as z.ZodType<RoomCommand>,
        requestIdOf: (command) => command.command.requestId,
        ackSchema: commandAckSchema,
        errorsSchema: roomCommandErrorsSchema,
        dispositionSchema: roomCommandDispositionSchema,
        build,
        send: (token, command) => api().roomCommand(token, command),
        lookup: (token, command) =>
          api().roomCommandDisposition(token, command),
      }),
    [act, api],
  );

  // An invitation link: take the seat once. Joining again as a member succeeds,
  // so a lost answer is simply asked again.
  const joining = useRef(false);
  const inviteToken = invitation?.token ?? null;
  const onInviteUsed = invitation?.onUsed;
  useEffect(() => {
    if (!inviteToken || !roomId || joining.current || !owner || !services)
      return;
    joining.current = true;
    void (async () => {
      let settled: "admitted" | "full" | "unavailable" = "unavailable";
      for (let attempt = 0; attempt < READ_ATTEMPTS; attempt += 1) {
        const result = await services.api
          .joinRoom(await ownerBearer(services, owner), roomId, {
            requestId: crypto.randomUUID(),
            token: inviteToken,
          })
          .catch(() => null);
        if (result?.status === "success") settled = "admitted";
        else if (result?.status === "fail")
          settled = "capacity" in result.data ? "full" : "unavailable";
        else continue;
        break;
      }
      setAdmission(settled);
      onInviteUsed?.();
    })();
  }, [inviteToken, roomId, owner, services, onInviteUsed]);

  // Play with a deck and no room yet: the room is made once, then the deck chosen in it.
  const creating = useRef(false);
  useEffect(() => {
    if (roomId || creating.current || !owner || !services) return;
    const deck = ownDecks.find((candidate) => candidate.id === deckId);
    const profile =
      profiles.data?.find((p) => p.key.includes("free")) ?? profiles.data?.[0];
    if (!deck || !profile) return;
    creating.current = true;
    void roomCommand("create", null, () => ({
      kind: "create",
      command: {
        requestId: crypto.randomUUID(),
        formatId: deck.format.id,
        profileId: profile.id,
        mode,
        competitive: false,
        visibility: "private",
      },
    })).then((outcome) => {
      if (outcome.state === "accepted") onRoom(outcome.ack.resourceId);
      else setCreateFailed(true);
    });
  }, [
    roomId,
    owner,
    services,
    ownDecks,
    deckId,
    profiles.data,
    mode,
    roomCommand,
    onRoom,
  ]);
  // A new room takes the deck Play was pressed for, once its revision is known.
  const choseFirst = useRef(false);
  const chooseDeck = useCallback(
    async (id: string): Promise<Outcome> => {
      const own = ownDecks.find((candidate) => candidate.id === id);
      const lent = lentDecks.find((candidate) => candidate.deckId === id);
      const revision = own?.currentRevisionId ?? lent?.currentRevisionId ?? null;
      if (!room || !roomId || !revision)
        return failed("Choose a saved deck.");
      if (own && own.format.id !== room.formatId)
        return failed("Choose a deck for this format.");
      const outcome = await roomCommand("select_deck", roomId, () => ({
        kind: "select_deck",
        command: {
          requestId: crypto.randomUUID(),
          roomId,
          expectedRevision: room.revision,
          deckRevisionId: revision,
        },
      }));
      return outcome.state === "accepted"
        ? succeeded(undefined)
        : failed(
            outcome.state === "rejected"
              ? refusal(outcome.errors)
              : UNCONFIRMED,
          );
    },
    [ownDecks, lentDecks, room, roomId, roomCommand],
  );
  useEffect(() => {
    if (choseFirst.current || !room || !deckId || !detail.data) return;
    const mine = detail.data.slots.items.find(
      (s) => s.accountId === owner?.accountId,
    );
    if (!mine || mine.deckRevisionId) return;
    choseFirst.current = true;
    void chooseDeck(deckId);
  }, [room, deckId, detail.data, owner?.accountId, chooseDeck]);

  const refetchRoom = detail.refetch;
  const refreshRoom = useCallback(async () => {
    if (!owner || !isCurrentSession(owner)) return null;
    const latest = await refetchRoom();
    return latest.isSuccess && isCurrentSession(owner) ? latest.data : null;
  }, [owner, isCurrentSession, refetchRoom]);

  /** Ready, Not ready, force start or add an AI seat: one journaled action on this room. */
  const control = useCallback(
    (
      action: "ready" | "unready" | "force-start" | "ai",
      recoverOnly = false,
      revision = room?.revision,
    ) => {
      if (!room || !roomId || !revision)
        return Promise.resolve({ state: "unknown" } as const);
      const kind: RoomActionKind =
        action === "force-start"
          ? "force_start"
          : action === "ai"
            ? "add_ai"
            : action;
      const schemas = {
        ready: [readyRoomErrorsSchema, readyRoomDispositionSchema],
        unready: [unreadyErrorsSchema, unreadyDispositionSchema],
        "force-start": [forceStartErrorsSchema, forceStartDispositionSchema],
        ai: [addAiErrorsSchema, addAiDispositionSchema],
      } as const;
      const [errorsSchema, dispositionSchema] = schemas[action];
      return act(kind, roomId, {
        commandSchema: revisionRequestSchema,
        ackSchema: roomConfigurationAckSchema,
        errorsSchema,
        dispositionSchema,
        build: recoverOnly
          ? null
          : () => ({
              requestId: crypto.randomUUID(),
              expectedRevision: revision,
            }),
        send: (token, command) =>
          api().roomControl(token, roomId, action, command),
        lookup: (token, command) => {
          const lookup = () => api().roomControlDisposition(token, roomId, action, command);
          return action === "ready"
            ? readyDisposition(command.expectedRevision, lookup, refreshRoom)
            : lookup();
        },
      });
    },
    [room, roomId, act, api, refreshRoom],
  );

  // The room says how things stand; a started game opens the match.
  const startedOnce = useRef(false);
  useEffect(() => {
    if (room?.state === "started" && !startedOnce.current) {
      startedOnce.current = true;
      onStarted();
    }
    if (room?.state === "countdown" || room?.state === "started")
      setIsStarting(null);
  }, [room?.state, onStarted]);

  const slots = useMemo(
    () =>
      [...(detail.data?.slots.items ?? [])].sort(
        (a, b) => Number(a.seatIndex) - Number(b.seatIndex),
      ),
    [detail.data],
  );
  const lobbyDeck = (deck: (typeof ownDecks)[number]): LobbyDeck => ({
    id: deck.id,
    name: deck.name,
    formatName: deck.format.name,
    appearance: {
      ...DEFAULT_APPEARANCE,
      faceArt:
        deck.faceCard?.kind === "official" ? deck.faceCard.artUrl : null,
    },
    hasCustomCards: deck.hasCustomCards ?? false,
  });

  if (gap === "loading") return { status: "loading" };
  if (gap)
    return {
      status:
        gap === "signed-out"
          ? "signed-out"
          : gap === "unregistered"
            ? "unregistered"
            : "unavailable",
    };
  if (!roomId)
    return createFailed ? { status: "unavailable" } : { status: "loading" };
  if (admission === "pending") return { status: "loading" };
  if (admission !== "admitted") return { status: admission };
  if (detail.isPending) return { status: "loading" };
  if (detail.data === null || detail.isError) return { status: "unavailable" };
  if (!detail.data || !room) return { status: "loading" };
  if (room.state === "closed") return { status: "closed" };
  const shownRoom = detail.data;

  const roomFormat = formatNames.get(room.formatId) ?? "";
  const profile = profiles.data?.find((p) => p.id === room.profileId) ?? null;
  const seatCount = Number(room.targetSeatCount ?? slots.length);
  const aiTierBySlot = new Map(
    (aiStatus.data?.items ?? []).map((item) => [item.slotId, item.aiTier]),
  );
  const seats: LobbySeat[] = slots.map((slot) => {
    if (slot.controllerKind === "ai") {
      const assignedOwn = slot.deckRevisionId
        ? ownDecks.find((d) => d.currentRevisionId === slot.deckRevisionId)
        : undefined;
      return {
        id: slot.id,
        kind: "ai",
        name: "AI Bot",
        portrait: null,
        isHost: false,
        isReady: slot.ready,
        deck: assignedOwn
          ? lobbyDeck(assignedOwn)
          : slot.deckRevisionId && slot.deckName
            ? {
                id: slot.deckRevisionId,
                name: slot.deckName,
                formatName: roomFormat,
                appearance: DEFAULT_APPEARANCE,
              }
            : "random",
        needsNewDeck: false,
        difficulty: aiTierBySlot.get(slot.id) ?? null,
      };
    }
    const isYou = slot.accountId === owner?.accountId;
    const enrichedSlot = enrichedSlotById.get(slot.id);
    const parsedArt = cardArtProfileSchema.safeParse(enrichedSlot?.cardArtProfile);
    const artUrl = parsedArt.success
      ? (slotArtMeta.data?.get(parsedArt.data.printingId) ?? null)
      : null;
    const seatPortrait: Portrait | null =
      parsedArt.success && artUrl
        ? {
            artUrl,
            crop: {
              x: parsedArt.data.cropX,
              y: parsedArt.data.cropY,
              scale: parsedArt.data.scale,
            },
          }
        : null;
    const seatSealId: PortraitSealId = resolvePortraitSealId({
      context: room.competitive ? "competitive" : "casual",
      selectedBadge: enrichedSlot?.selectedBadge ?? null,
      activePatreonTier:
        enrichedSlot?.supporterTier ??
        (enrichedSlot?.supporter ? "initiate" : null),
      highestRank: enrichedSlot?.highestRank ?? null,
      formatRank: enrichedSlot?.formatRank ?? null,
    });
    const own = isYou
      ? ownDecks.find((deck) => deck.currentRevisionId === slot.deckRevisionId)
      : undefined;
    const borrowed =
      isYou && !own && slot.deckRevisionId
        ? lentDecks.find((deck) => deck.currentRevisionId === slot.deckRevisionId)
        : undefined;
    return {
      id: slot.id,
      kind: isYou ? "you" : "person",
      name: isYou ? "You" : (names.get(slot.accountId ?? "") ?? ""),
      portrait: seatPortrait,
      sealId: seatSealId,
      isHost: slot.accountId === room.hostId,
      isReady: slot.ready,
      deck: isYou
        ? own
          ? lobbyDeck(own)
          : borrowed
            ? {
                id: borrowed.deckId,
                name: borrowed.name,
                formatName: formatNames.get(borrowed.formatId) ?? roomFormat,
                appearance: {
                  ...DEFAULT_APPEARANCE,
                  faceArt: borrowed.faceArtUrl ?? null,
                },
                lentByHost: true,
                hasCustomCards: borrowed.hasCustomCards ?? false,
              }
            : slot.deckRevisionId
              ? "selected"
              : null
        : "private",
      needsNewDeck: !!own && own.format.id !== room.formatId,
      difficulty: null,
    };
  });
  for (let index = seats.length; index < seatCount; index += 1)
    seats.push({
      id: `open-${index}`,
      kind: "open",
      name: "Open seat",
      portrait: null,
      isHost: false,
      isReady: false,
      deck: null,
      needsNewDeck: false,
      difficulty: null,
    });
  const yourSeat = seats.find((seat) => seat.kind === "you");
  const enrichedRoom = enriched.data?.room ?? null;
  const rules: LobbyRules = {
    format: roomFormat,
    tableRules: profile ? profileName(profile.key) : "",
    players: seatCount,
    match: MATCH_LABEL[room.structure],
    planechase: enrichedRoom ? enrichedRoom.planechaseEnabled : null,
    influence: enrichedRoom
      ? enrichedRoom.rangeOfInfluence === null
        ? "All"
        : String(enrichedRoom.rangeOfInfluence)
      : null,
    allowCustomCards: room.allowCustomCards ?? false,
    shareHostDecks: room.shareHostDecks ?? false,
  };
  const limitedDraft: LobbyLimitedDraft | null = limitedDraftQuery.data
    ? {
        draftId: limitedDraftQuery.data.draftId,
        step: limitedDraftQuery.data.step,
        complete: limitedDraftQuery.data.complete,
        picked: limitedDraftQuery.data.picked,
        pack: limitedDraftQuery.data.pack.map((item) => {
          const meta = draftCardMeta.data?.get(item.printingId);
          return {
            itemId: item.itemId,
            printingId: item.printingId,
            name: meta?.name ?? "",
            faceUrl: meta?.faceUrl ?? null,
          };
        }),
        poolCount: limitedDraftQuery.data.pool.length,
        pickCard: async (itemId) => {
          const current = limitedDraftQuery.data;
          if (!current) return failed(COULDNT);
          const res = await api()
            .pickLimitedDraftCard(await bearer(), roomId, {
              draftId: current.draftId,
              step: current.step,
              itemId,
              requestId: crypto.randomUUID(),
            })
            .catch(() => null);
          if (res?.status !== "success") {
            return failed(
              res?.status === "fail" ? refusal(res.data) : COULDNT,
            );
          }
          await queries.invalidateQueries({
            queryKey: ["room-limited-draft", owner?.accountId, roomId],
          });
          return succeeded(undefined);
        },
        sealPool: async () => {
          const res = await api()
            .sealLimitedDraftPool(await bearer(), roomId)
            .catch(() => null);
          if (res?.status !== "success") {
            return failed(
              res?.status === "fail" ? refusal(res.data) : COULDNT,
            );
          }
          await queries.invalidateQueries({
            queryKey: ["room-limited-draft", owner?.accountId, roomId],
          });
          return succeeded(undefined);
        },
      }
    : null;
  const phase: Phase =
    room.state === "started"
      ? "started"
      : isStarting === "unconfirmed"
        ? "start-unconfirmed"
        : isStarting === "starting"
          ? "starting"
          : room.state === "countdown"
            ? "countdown"
            : "open";
  const ownEligible = ownDecks
    .filter(
      (deck) =>
        deck.format.id === room.formatId &&
        deck.currentRevisionId &&
        (!deck.hasCustomCards || Boolean(room.allowCustomCards)),
    )
    .map(lobbyDeck);
  const lentEligible: LobbyDeck[] =
    !isHost && room.shareHostDecks
      ? lentDecks
          .filter((deck) => !ownEligible.some((own) => own.id === deck.deckId))
          .map((deck) => ({
            id: deck.deckId,
            name: deck.name,
            formatName: formatNames.get(deck.formatId) ?? roomFormat,
            appearance: {
              ...DEFAULT_APPEARANCE,
              faceArt: deck.faceArtUrl ?? null,
            },
            lentByHost: true,
            hasCustomCards: deck.hasCustomCards ?? false,
          }))
      : [];
  const eligible = [...ownEligible, ...lentEligible];
  const settle = (outcome: RoomOutcome<unknown>): Outcome =>
    outcome.state === "accepted"
      ? succeeded(undefined)
      : failed(
          outcome.state === "rejected" ? refusal(outcome.errors) : UNCONFIRMED,
        );
  const leave = (recoverOnly: boolean) => {
    setDeparture(
      recoverOnly
        ? { stage: "unconfirmed", isChecking: true }
        : { stage: "pending" },
    );
    void roomCommand(
      "leave",
      roomId,
      recoverOnly
        ? null
        : () => ({
            kind: "leave",
            command: {
              requestId: crypto.randomUUID(),
              roomId,
              expectedRevision: room.revision,
            },
          }),
    ).then((outcome) => {
      if (outcome.state === "accepted") onLeave();
      else if (outcome.state === "rejected")
        setDeparture({ stage: "rejected" });
      else setDeparture({ stage: "unconfirmed", isChecking: false });
    });
  };
  const startGame = async (recoverOnly: boolean): Promise<Outcome> => {
    setIsStarting("starting");
    const outcome = await control("force-start", recoverOnly);
    if (outcome.state === "unknown") setIsStarting("unconfirmed");
    else if (outcome.state === "rejected") setIsStarting(null);
    return settle(outcome);
  };

  return {
    status: "ready",
    mode,
    rules,
    seats,
    isHost,
    yourDeck:
      yourSeat && typeof yourSeat.deck === "object" ? yourSeat.deck : null,
    phase,
    deadline: room.countdownAt ? Date.parse(room.countdownAt) : null,
    notice,
    dismissNotice: () => setNotice(null),
    decks: {
      state: library.isError
        ? "failed"
        : library.isPending
          ? "loading"
          : "ready",
      items: eligible,
    },
    reloadDecks: () => void library.refetch(),
    chooseDeck,
    setReady: async (ready) => settle(ready
      ? await readySeat(shownRoom, refreshRoom, revision => control("ready", false, revision))
      : await control("unready")),
    start: isHost ? () => startGame(false) : null,
    checkStart: () => void startGame(true),
    setController: isHost
      ? async (seatId, kind) => {
          if (kind === "ai") {
            const before = new Set(
              slots.filter((s) => s.controllerKind === "ai").map((s) => s.id),
            );
            const added = await control("ai");
            if (added.state !== "accepted") return settle(added);
            // The new AI seat is prepared with Random Deck before it can be ready.
            const fresh = await detail.refetch();
            const seat = fresh.data?.slots.items.find(
              (s) => s.controllerKind === "ai" && !before.has(s.id),
            );
            const revision = fresh.data?.room.revision;
            if (!seat || !revision) return failed(UNCONFIRMED);
            const prepared = await act("bootstrap_ai", seat.id, {
              commandSchema: bootstrapRequestSchema,
              ackSchema: bootstrapAckSchema,
              errorsSchema: bootstrapErrorsSchema,
              dispositionSchema: bootstrapDispositionSchema,
              build: () => ({
                requestId: crypto.randomUUID(),
                expectedRevision: revision,
                deckRevisionId: null,
              }),
              send: (token, command) =>
                api().bootstrapAi(token, seat.id, command),
              lookup: (token, command) =>
                api().bootstrapAiDisposition(token, seat.id, command),
            });
            return settle(prepared);
          }
          const slot = slots.find((candidate) => candidate.id === seatId);
          if (!slot || slot.controllerKind !== "ai") return failed(COULDNT);
          const outcome = await act("remove_ai", slot.id, {
            commandSchema: revisionRequestSchema,
            ackSchema: z.strictObject({ resourceId: z.string() }),
            errorsSchema: removeAiErrorsSchema,
            dispositionSchema: removeAiDispositionSchema,
            build: () => ({
              requestId: crypto.randomUUID(),
              expectedRevision: room.revision,
            }),
            send: (token, command) => api().removeAi(token, slot.id, command),
            lookup: (token, command) =>
              api().removeAiDisposition(token, slot.id, command),
          });
          return settle(outcome);
        }
      : null,
    setDifficulty: isHost
      ? async (seatId, tier) => {
          const outcome = await act("set_ai_tier", seatId, {
            commandSchema: setAiTierRequestSchema,
            ackSchema: roomConfigurationAckSchema,
            errorsSchema: setAiTierErrorsSchema,
            dispositionSchema: setAiTierDispositionSchema,
            build: () => ({
              requestId: crypto.randomUUID(),
              expectedRevision: room.revision,
              tier,
            }),
            send: (token, command) => api().setAiTier(token, seatId, command),
            lookup: (token, command) =>
              api().setAiTierDisposition(token, seatId, command),
          });
          if (outcome.state === "accepted" && owner) {
            await queries.invalidateQueries({
              queryKey: ["room-ai", owner.accountId, roomId],
            });
          }
          return settle(outcome);
        }
      : null,
    aiQuota: aiQuotaQuery.data
      ? {
          displayUnlimited: aiQuotaQuery.data.displayUnlimited,
          dailyLimit: aiQuotaQuery.data.dailyLimit,
          remainingToday: aiQuotaQuery.data.remainingToday,
          basicCooldown: aiQuotaQuery.data.basicCooldown,
          requiredAdvanced: seats.filter(
            (seat) => seat.kind === "ai" && seat.difficulty === "advanced",
          ).length,
          resetsAt: aiQuotaQuery.data.resetsAt,
        }
      : null,
    setAiDeck: isHost
      ? async (seatId, chosenDeckId) => {
          const deckRevisionId =
            chosenDeckId === RANDOM_DECK
              ? null
              : (ownDecks.find((d) => d.id === chosenDeckId)
                  ?.currentRevisionId ??
                lentDecks.find((d) => d.deckId === chosenDeckId)
                  ?.currentRevisionId ??
                null);
          if (chosenDeckId !== RANDOM_DECK && !deckRevisionId) {
            return failed("Choose a saved deck.");
          }
          const outcome = await act("set_ai_deck", seatId, {
            commandSchema: setAiDeckRequestSchema,
            ackSchema: roomConfigurationAckSchema,
            errorsSchema: setAiDeckErrorsSchema,
            dispositionSchema: setAiDeckDispositionSchema,
            build: () => ({
              requestId: crypto.randomUUID(),
              expectedRevision: room.revision,
              deckRevisionId,
            }),
            send: (token, command) =>
              api().setAiSlotDeck(token, seatId, command),
            lookup: (token, command) =>
              api().setAiSlotDeckDisposition(token, seatId, command),
          });
          if (outcome.state === "accepted" && owner) {
            await queries.invalidateQueries({
              queryKey: ["room-ai", owner.accountId, roomId],
            });
          }
          return settle(outcome);
        }
      : null,
    rulesChoices:
      isHost && configuration.data && profiles.data
        ? {
            formats:
              !room.competitive && formatNames.size > 0
                ? [...formatNames.values()]
                    .filter((name) => isConstructedFormat(name))
                    .sort((a, b) => a.localeCompare(b))
                : [roomFormat],
            tableRules: profiles.data
              .filter(
                (p) =>
                  Number(p.minimumSeats) <= slots.length &&
                  Number(p.seatCapacity) >=
                    slots.filter((s) => s.accountId).length,
              )
              .map((p) => profileName(p.key)),
            players: [seatCount],
            matches: ["Single game", "Best of three"],
            planechase: !room.competitive,
            influences: !room.competitive ? ["1", "2", "3", "4", "5"] : [],
            allowCustomCards: mode === "open" && !room.competitive,
            shareHostDecks: mode === "open" && !room.competitive,
            canEnableSupporterOptions: ownProfile.data?.supporter ?? false,
          }
        : null,
    applyRules:
      isHost && configuration.data && profiles.data
        ? async (next) => {
            const chosen = profiles.data.find(
              (p) => profileName(p.key) === next.tableRules,
            );
            const config = configuration.data;
            if (!chosen || !config) return failed(COULDNT);

            let currentRevision = room.revision;
            const nextFormatEntry = [...formatNames.entries()].find(
              ([, label]) => label === next.format,
            );
            const nextFormatId = nextFormatEntry?.[0] ?? room.formatId;
            const parsedInfluence =
              next.influence !== null && next.influence !== "All"
                ? Number.parseInt(next.influence, 10)
                : null;
            const validInfluence =
              parsedInfluence !== null &&
              Number.isInteger(parsedInfluence) &&
              parsedInfluence >= 1 &&
              parsedInfluence <= 5
                ? parsedInfluence
                : undefined;
            const optionsChanged =
              !room.competitive &&
              (nextFormatId !== room.formatId ||
                (next.planechase !== null &&
                  next.planechase !==
                    (enrichedRoom?.planechaseEnabled ?? false)) ||
                (validInfluence !== undefined &&
                  validInfluence !== (enrichedRoom?.rangeOfInfluence ?? null)) ||
                Boolean(next.allowCustomCards) !==
                  Boolean(room.allowCustomCards) ||
                Boolean(next.shareHostDecks) !== Boolean(room.shareHostDecks));
            if (optionsChanged) {
              const optRes = await api()
                .updateRoomOptions(await bearer(), roomId, {
                  ...(nextFormatId !== room.formatId
                    ? { formatId: nextFormatId }
                    : {}),
                  ...(next.planechase !== null
                    ? { planechaseEnabled: next.planechase }
                    : {}),
                  ...(validInfluence !== undefined
                    ? { rangeOfInfluence: validInfluence }
                    : {}),
                  ...(mode === "open"
                    ? {
                        allowCustomCards: Boolean(next.allowCustomCards),
                        shareHostDecks: Boolean(next.shareHostDecks),
                      }
                    : {}),
                })
                .catch(() => null);
              if (!optRes || optRes.status !== "success") {
                return failed(
                  optRes?.status === "fail" ? refusal(optRes.data) : COULDNT,
                );
              }
              currentRevision = optRes.data.room.revision;
              await queries.invalidateQueries({
                queryKey: ["room", owner?.accountId],
              });
            }

            const structuralChanged =
              chosen.id !== room.profileId ||
              next.match !== MATCH_LABEL[room.structure];
            if (!structuralChanged && optionsChanged) {
              return succeeded(undefined);
            }

            const outcome = await act("configure", roomId, {
              commandSchema: configureRoomSchema,
              ackSchema: roomConfigurationAckSchema,
              errorsSchema: roomConfigurationErrorsSchema,
              dispositionSchema: roomConfigurationDispositionSchema,
              build: () => ({
                requestId: crypto.randomUUID(),
                expectedRevision: currentRevision,
                profileId: chosen.id,
                structure: (next.match === "Best of three" ? "bo3" : "bo1") as
                  | "bo1"
                  | "bo3",
                teams: config.teams,
              }),
              send: (token, command) =>
                api().configureRoom(token, roomId, command),
              lookup: (token, command) =>
                api().configureRoomDisposition(token, roomId, command),
            });
            return settle(outcome);
          }
        : null,
    findPlayers: isHost ? findPlayers : null,
    invite: isHost ? invite : null,
    limitedDraft,
    // A copied address must open in a browser, which an installed app's own address cannot.
    inviteLink:
      isHost && !isTauri()
        ? async () => {
            const kept = inviteLinks.current.get(roomId);
            if (kept) return succeeded(kept);
            const result = await api()
              .issueRoomInvitation(await bearer(), roomId, {
                requestId: crypto.randomUUID(),
                expectedRevision: room.revision,
              })
              .catch(() => null);
            if (result?.status !== "success")
              return failed(
                result?.status === "fail" ? refusal(result.data) : COULDNT_LINK,
              );
            const address = inviteAddress(
              window.location.origin,
              import.meta.env.BASE_URL,
              { mode, roomId, token: result.data.token },
            );
            inviteLinks.current.set(roomId, address);
            return succeeded(address);
          }
        : null,
    departure,
    beginDeparture: () => setDeparture({ stage: "confirm" }),
    cancelDeparture: () => setDeparture(null),
    confirmDeparture: () => leave(false),
    checkDeparture: () => leave(true),
  };
}
