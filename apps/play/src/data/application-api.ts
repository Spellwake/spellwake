/** Original-bearer application transport. Neither worker keys nor vendor bodies belong here. */
import { z } from "zod";
import { publicOrigin } from "../lib/public-config";
import {
  admissionBlock,
  continuesTournament,
  explainUpdate,
  isNewAdmission,
  playVersion,
  trackWrite,
} from "../play/match-admission";
export { publicOrigin } from "../lib/public-config";
import {
  addAiDispositionSchema,
  aiQuotaStatusSchema,
  aiStatusPageSchema,
  appearanceSchema,
  type AppearanceSelection,
  bootstrapAckSchema,
  bootstrapDispositionSchema,
  bootstrapRequestSchema,
  configureRoomSchema,
  forceStartDispositionSchema,
  hostRoomConfigurationSchema,
  publicProfileArtSchema,
  readyRoomDispositionSchema,
  removeAiDispositionSchema,
  revisionRequestSchema,
  roomCommandDispositionSchema,
  roomCommandSchema,
  roomConfigurationAckSchema,
  roomConfigurationDispositionSchema,
  roomDetailSchema,
  setAiDeckDispositionSchema,
  setAiDeckRequestSchema,
  setAiTierDispositionSchema,
  setAiTierRequestSchema,
  customCardArchiveRequestSchema,
  customCardCompileInputSchema,
  customCardCompileResultSchema,
  customCardMutationAckSchema,
  customCardPageSchema,
  customCardRevisionViewSchema,
  quickTestAckSchema,
  quickTestCommandSchema,
  saveCustomCardRequestSchema,
  savedCustomCardResponseSchema,
  standardizeResultSchema,
  visionImportRequestSchema,
  visionImportResultSchema,
  type CustomCardArchiveRequest,
  type CustomCardCompileInput,
  type QuickTestCommand,
  type SaveCustomCardRequest,
  type SetAiDeckRequest,
  type VisionImportRequest,
  profileConfigurationPageSchema,
  tableProfilePageSchema,
  unreadyDispositionSchema,
  validAiStatusPage,
  validHostRoomConfiguration,
  validRoomConfigurationAck,
  validRoomDetail,
  type ConfigureRoom,
  type RoomCommand,
  cubeListResponseSchema,
  cubeModeSchema,
  cubeRulesSchema,
  cubeEntryInputSchema,
  cubeCustomEntryInputSchema,
  type CubeMode,
  type CubeRules,
  type CubeEntryInput,
  type CubeCustomEntryInput,
  eventSummarySchema,
  eventParticipantSchema,
  eventPrizeSlotSchema,
  activeSessionResponseSchema,
  type EventPlayMode,
  type EventState,
} from "@spellwake/application-contracts";
import {
  accountSessionSchema,
  patreonLinkRequestSchema,
  patreonCompleteRequestSchema,
  patreonLinkStartSchema,
  patreonLinkStatusSchema,
  type PatreonLinkRequest,
  type PatreonCompleteRequest,
  apiResponseSchema,
  checkoutInputSchema,
  commandAckSchema,
  identifierSchema,
  inventoryPageSchema,
  purchaseSchema,
  registerAccountSchema,
  registeredAccountSchema,
  accountSummarySchema,
  deckLibraryPageSchema,
  cosmeticCatalogueSchema,
  purchasePageSchema,
  createDeckSchema,
  saveDeckSchema,
  deckDetailSchema,
  deckFormatPageSchema,
  type CreateDeck,
  type SaveDeck,
  type ChangeDeckSettings,
  changeDeckSettingsSchema,
  type ChangeProfileDefaults,
  changeProfileDefaultsSchema,
  profileDefaultsDispositionSchema,
  deckCommandSchema,
  deckCommandDispositionSchema,
  type DeckCommand,
  cardPageSchema,
  setPageSchema,
  printingPageSchema,
  catalogueQuerySchema,
  catalogueLookupSchema,
  catalogueLabelsSchema,
  type CatalogueLookup,
  namedPrintingQuerySchema,
  requestDeletionSchema,
  observeDeletionSchema,
  deletionObservationSchema,
  type RequestDeletion,
  type ObserveDeletion,
  socialCommandSchema,
  socialCommandDispositionSchema,
  type SocialCommand,
  socialPeoplePageSchema,
  socialStatusSchema,
  socialDirectoryQuerySchema,
  directMessagePageSchema,
  messageCursorSchema,
  messagePositionBefore,
  type MessageCursor,
  DIRECT_MESSAGE_PAGE_LIMIT,
  markDirectReadSchema,
  directReadDispositionSchema,
  type MarkDirectRead,
  packProductPageSchema,
  ownedPackQuoteSchema,
  packQuantitySchema,
  PACK_PRODUCT_PAGE_LIMIT,
  ownedPredictionPublicationSourceSchema,
  predictionSourcePreparationSchema,
  ownedPredictionMarketSchema,
  predictionMarketPageSchema,
  predictionOrderPageSchema,
  predictionPositionPageSchema,
  predictionCommandSchema,
  predictionCommandDispositionSchema,
  predictionAckMatches,
  type PredictionCommand,
  economyCommandSchema,
  economyCommandDispositionSchema,
  economyAckMatches,
  type EconomyCommand,
  ownedPackOutcomeSchema,
  ownedTradeSchema,
  ownedListingSchema,
  tradePageSchema,
  listingPageSchema,
  tradePageQuerySchema,
  marketPageQuerySchema,
  EXCHANGE_PAGE_LIMIT,
  type TradePageQuery,
  type MarketPageQuery,
} from "@spellwake/application-contracts";

import {
  importDeckAckSchema,
  importDeckDispositionSchema,
  importDeckSchema,
  resolveCubeLinkRequestSchema,
  resolveCubeLinkResponseSchema,
  resolveDeckLinkRequestSchema,
  resolveDeckLinkResponseSchema,
  ownProfileArtSchema,
  validOwnProfileArt,
  type ImportDeck,
  cardMetadataBatchSchema,
  richCardSearchPageSchema,
  duplicateDeckAckSchema,
  richCosmeticPageSchema,
  kofiStartSchema,
  kofiCheckoutSchema,
  kofiClaimSchema,
  kofiClaimResultSchema,
  profileBadgeResultSchema,
  patreonAccountStatusSchema,
  billingPortalSessionSchema,
  leaderboardPageSchema,
  playerPublicSummarySchema,
  marketSearchPageSchema,
  tradeSessionEnvelopeSchema,
  tradeSessionListSchema,
  predictionSearchPageSchema,
  roomGameHandoffSchema,
  roomEnrichedDetailSchema,
  issueInvitationSchema,
  issuedInvitationSchema,
  joinRoomSchema,
  joinRoomAckSchema,
  roomInviteNotificationAckSchema,
  limitedDraftStateSchema,
  limitedDraftAckSchema,
  dmAttachmentMessageSchema,
  openingChoiceResponseSchema,
  playerViewSchema,
  playerChoicePageSchema,
  type PlayerChoiceQuery,
  playerCommandResponseSchema,
  type PlayerCommandResponse,
  developerCardsSchema,
  playerStreamFrameSchema,
  playerReconnectRequestSchema,
  playerReconnectSchema,
  playerHistoryPageSchema,
  playerReplayFrameSchema,
  playerReplayRequestSchema,
  playerHistoryQuerySchema,
  playerReceiptQuerySchema,
  playerReceiptSchema,
  sealedProductCatalogResponseSchema,
  deckBracketBadgeSchema,
  gameEntropyCommitmentSchema,
  matchEntropyRevealSchema,
  collectionEventCalendarResponseSchema,
  limitedPodRosterSchema,
  limitedEnrollAckSchema,
  eventResourceAckSchema,
  accountTrophiesResponseSchema,
  spectatorStreamWindowSchema,
  marketFillAckSchema,
  marketBuyOrderAckSchema,
  buyListingPartialRequestSchema,
  placeBuyOrderRequestSchema,
  fillBuyOrderRequestSchema,
  type BuyListingPartialRequest,
  type PlaceBuyOrderRequest,
  type FillBuyOrderRequest,
  type PlayerCommand,
  type PlayerCursor,
  type PlayerHistoryQuery,
  type PlayerReceipt,
  type PlayerReceiptQuery,
  type PlayerReconnectRequest,
  type PlayerReplayRequest,
  type PlayerSnapshot,
  type PlayerStreamFrame,
} from "@spellwake/application-contracts";

export type ApiResponse<T> =
  | { status: "success"; data: T }
  | { status: "fail"; data: Record<string, string> }
  | {
      status: "error";
      message: string;
      code?: string | undefined;
      data?: unknown;
    };
const unavailable = {
  status: "error",
  message: "Spellwake is temporarily unavailable.",
  code: "unavailable",
} satisfies ApiResponse<never>;

/** Bound decoded response bytes, including when Content-Length is absent or misleading. */
async function boundedJson(response: Response): Promise<unknown> {
  const reader = response.body?.getReader();
  if (!reader) return null;
  const parts: Uint8Array[] = [];
  let size = 0;
  try {
    for (;;) {
      const next = await reader.read();
      if (next.done) break;
      size += next.value.byteLength;
      if (size > 1024 * 1024) {
        await reader.cancel();
        return null;
      }
      parts.push(next.value);
    }
    const bytes = new Uint8Array(size);
    let offset = 0;
    for (const part of parts) {
      bytes.set(part, offset);
      offset += part.byteLength;
    }
    return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } finally {
    reader.releaseLock();
  }
}

/** The room actions that name a room and the revision they were decided against. */
export type RoomControl = "ready" | "unready" | "force-start" | "ai";
/** What became of a room action: accepted with the new revision, refused, or not known. */
export type RoomControlDisposition =
  | z.infer<typeof readyRoomDispositionSchema>
  | z.infer<typeof unreadyDispositionSchema>
  | z.infer<typeof forceStartDispositionSchema>
  | z.infer<typeof addAiDispositionSchema>;
const ROOM_CONTROL_DISPOSITIONS: Record<
  RoomControl,
  z.ZodType<RoomControlDisposition>
> = {
  ready: readyRoomDispositionSchema as z.ZodType<RoomControlDisposition>,
  unready: unreadyDispositionSchema as z.ZodType<RoomControlDisposition>,
  "force-start":
    forceStartDispositionSchema as z.ZodType<RoomControlDisposition>,
  ai: addAiDispositionSchema as z.ZodType<RoomControlDisposition>,
};

const playerReceiptsResponseSchema = z.strictObject({
  receipts: z.array(playerReceiptSchema).max(100),
});

export class ApplicationApi {
  private constructor(
    readonly origin: string,
    private readonly transport: (
      input: RequestInfo | URL,
      init?: RequestInit,
    ) => Promise<Response>,
  ) {}

  /** Invalid origins never construct a credential-bearing transport. */
  static create(
    origin: string,
    transport: (
      input: RequestInfo | URL,
      init?: RequestInit,
    ) => Promise<Response> = (input, init) => fetch(input, init),
  ): ApplicationApi | null {
    const validated = publicOrigin(origin);
    return validated ? new ApplicationApi(validated, transport) : null;
  }

  private async request<T>(
    path: string,
    bearer: string | null,
    schema: z.ZodType<T>,
    input?: unknown,
    signal?: AbortSignal,
    methodOverride?: "GET" | "POST" | "PATCH" | "DELETE",
    timeoutMs = 15000,
    extraHeaders?: Record<string, string>,
  ): Promise<ApiResponse<T>> {
    if (
      bearer !== null &&
      (bearer.length < 1 || bearer.length > 16384 || /\s/.test(bearer))
    )
      return { status: "fail", data: { session: "unauthorized" } };
    const method = methodOverride ?? (input === undefined ? "GET" : "POST");
    const admission = isNewAdmission(method, path, input);
    if (admission) {
      const reason = await admissionBlock();
      if (reason && !(await continuesTournament(path, async () => {
        if (!bearer) return null;
        const session = await this.readMyActiveSession(bearer, signal);
        return session.status === "success" ? session.data.activeSyncEvent : null;
      }))) {
        explainUpdate(reason);
        return { status: "fail", data: { update: "required" } };
      }
    }
    const finishWrite = method === "GET" ? null : trackWrite();
    try {
      const response = await this.transport(this.origin + path, {
        method,
        headers: {
          ...(bearer === null ? {} : { Authorization: `Bearer ${bearer}` }),
          ...(input === undefined
            ? {}
            : { "Content-Type": "application/json" }),
          ...(extraHeaders ?? {}),
          ...(admission ? { "X-Spellwake-Version": playVersion } : {}),
        },
        ...(input === undefined ? {} : { body: JSON.stringify(input) }),
        signal: signal
          ? AbortSignal.any([signal, AbortSignal.timeout(timeoutMs)])
          : AbortSignal.timeout(timeoutMs),
        credentials: "omit",
        redirect: "error",
        cache: "no-store",
        referrerPolicy: "no-referrer",
      });
      const result = apiResponseSchema(schema).safeParse(
        await boundedJson(response),
      );
      if (!result.success || (result.data.status === "success" && !response.ok))
        return unavailable;
      if (admission && result.data.status === "fail" && result.data.data.update === "required")
        explainUpdate();
      return result.data;
    } catch {
      // Do not log a fetch/parse exception: it may contain the bearer or body.
      if (!signal?.aborted)
        console.warn("application_api code=request_unavailable");
      return unavailable;
    } finally {
      finishWrite?.();
    }
  }

  session(bearer: string, signal?: AbortSignal) {
    return this.request(
      "/v1/session",
      bearer,
      accountSessionSchema,
      undefined,
      signal,
    );
  }
  requestDeletion(
    bearer: string,
    input: RequestDeletion,
    signal?: AbortSignal,
  ) {
    const parsed = requestDeletionSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/account/deletion",
          bearer,
          commandAckSchema,
          parsed.data,
          signal,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof commandAckSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  /** The capability is sent only in the bounded POST body, with no account bearer. */
  async observeDeletion(
    input: ObserveDeletion,
    signal?: AbortSignal,
  ): Promise<ApiResponse<z.infer<typeof deletionObservationSchema>>> {
    const parsed = observeDeletionSchema.safeParse(input);
    if (!parsed.success)
      return { status: "fail", data: { observer: "unavailable" } };
    const result = await this.request(
      "/v1/account/deletion/observe",
      null,
      deletionObservationSchema,
      parsed.data,
      signal,
    );
    if (
      result.status === "success" &&
      (result.data.accountId !== parsed.data.accountId ||
        result.data.requestId !== parsed.data.requestId)
    )
      return unavailable;
    return result;
  }
  account(bearer: string, signal?: AbortSignal) {
    return this.request(
      "/v1/account",
      bearer,
      accountSummarySchema,
      undefined,
      signal,
    );
  }
  async decks(
    bearer: string,
    after: string | null = null,
    signal?: AbortSignal,
  ): Promise<ApiResponse<z.infer<typeof deckLibraryPageSchema>>> {
    if (after !== null && !identifierSchema.safeParse(after).success)
      return { status: "fail", data: { query: "invalid" } };
    const result = await this.request(
      `/v1/decks?limit=100${after ? `&after=${after}` : ""}`,
      bearer,
      deckLibraryPageSchema,
      undefined,
      signal,
    );
    if (result.status === "success") {
      const expected =
        result.data.items.length === 100 ? result.data.items.at(-1)?.id : null;
      if (
        result.data.nextCursor !== expected ||
        (after && result.data.items.some((item) => item.id <= after))
      )
        return unavailable;
    }
    return result;
  }
  register(bearer: string, username: string) {
    const parsed = registerAccountSchema.safeParse({ username });
    return parsed.success
      ? this.request(
          "/v1/account",
          bearer,
          registeredAccountSchema,
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof registeredAccountSchema>>>({
          status: "fail",
          data: { username: "invalid" },
        });
  }
  cosmetics(bearer: string, after: string | null = null, signal?: AbortSignal) {
    return this.storePage(
      "/v1/cosmetics",
      bearer,
      cosmeticCatalogueSchema,
      (item) => item.id,
      after,
      signal,
    );
  }
  purchases(bearer: string, after: string | null = null, signal?: AbortSignal) {
    return this.storePage(
      "/v1/purchases",
      bearer,
      purchasePageSchema,
      (item) => item.purchaseId,
      after,
      signal,
    );
  }
  private async storePage<
    Page extends { items: unknown[]; nextCursor: string | null },
  >(
    path: string,
    bearer: string,
    schema: z.ZodType<Page>,
    id: (item: Page["items"][number]) => string,
    after: string | null,
    signal?: AbortSignal,
    query?: URLSearchParams,
    limit = 100,
  ) {
    if (
      !Number.isInteger(limit) ||
      limit < 1 ||
      limit > 100 ||
      (after !== null && !identifierSchema.safeParse(after).success)
    )
      return {
        status: "fail",
        data: { query: "invalid" },
      } satisfies ApiResponse<never>;
    const parameters = new URLSearchParams(query);
    parameters.set("limit", String(limit));
    if (after) parameters.set("after", after);
    const result = await this.request(
      `${path}?${parameters}`,
      bearer,
      schema,
      undefined,
      signal,
    );
    if (result.status === "success") {
      const last = result.data.items.at(-1);
      const expected =
        result.data.items.length === limit && last ? id(last) : null;
      if (
        result.data.items.length > limit ||
        result.data.nextCursor !== expected ||
        (after && result.data.items.some((item) => id(item) <= after))
      )
        return unavailable;
    }
    return result;
  }
  cards(
    bearer: string,
    query: string,
    exact = false,
    after: string | null = null,
    signal?: AbortSignal,
  ) {
    const parsed = catalogueQuerySchema.safeParse({ query, exact });
    if (!parsed.success)
      return Promise.resolve({
        status: "fail",
        data: { query: "invalid" },
      } satisfies ApiResponse<never>);
    return this.storePage(
      "/v1/cards",
      bearer,
      cardPageSchema,
      (card) => card.id,
      after,
      signal,
      new URLSearchParams({
        query: parsed.data.query,
        exact: String(parsed.data.exact),
      }),
    );
  }
  async resolveCardNames(
    bearer: string,
    names: readonly string[],
    signal?: AbortSignal,
  ): Promise<
    ApiResponse<{
      items: Array<{
        name: string;
        state: "resolved" | "missing" | "ambiguous";
        definitionId: string | null;
        printingId?: string | null | undefined;
      }>;
    }>
  > {
    if (names.length === 0 || names.length > 200) {
      return { status: "fail", data: { query: "invalid" } };
    }
    const schema = z.strictObject({
      items: z.array(
        z.strictObject({
          name: z.string(),
          state: z.enum(["resolved", "missing", "ambiguous"]),
          definitionId: identifierSchema.nullable(),
          printingId: identifierSchema.nullable().optional(),
        }),
      ),
    });
    return this.request(
      "/v1/cards/resolve-names",
      bearer,
      schema,
      { names: [...names] },
      signal,
    );
  }
  async printings(
    bearer: string,
    definitionId: string,
    after: string | null = null,
    signal?: AbortSignal,
  ) {
    if (!identifierSchema.safeParse(definitionId).success)
      return {
        status: "fail",
        data: { definition: "invalid" },
      } satisfies ApiResponse<never>;
    const result = await this.storePage(
      `/v1/cards/${definitionId}/printings`,
      bearer,
      printingPageSchema,
      (printing) => printing.id,
      after,
      signal,
    );
    if (
      result.status === "success" &&
      result.data.items.some(
        (printing) => printing.definitionId !== definitionId,
      )
    )
      return unavailable;
    return result;
  }
  async catalogue(
    bearer: string,
    input: CatalogueLookup,
    signal?: AbortSignal,
  ) {
    const parsed = catalogueLookupSchema.safeParse(input);
    if (!parsed.success)
      return {
        status: "fail",
        data: { query: "invalid" },
      } satisfies ApiResponse<never>;
    const result = await this.request(
      "/v1/catalogue/resolve",
      bearer,
      catalogueLabelsSchema,
      parsed.data,
      signal,
    );
    if (
      result.status === "success" &&
      (result.data.cards.some(
        (card) => !parsed.data.definitionIds.includes(card.id),
      ) ||
        result.data.printings.some(
          (printing) => !parsed.data.printingIds.includes(printing.id),
        ))
    )
      return unavailable;
    return result;
  }
  namedPrintings(
    bearer: string,
    name: string,
    hints: { setCode?: string; collectorNumber?: string } = {},
    after: string | null = null,
    signal?: AbortSignal,
  ) {
    const parsed = namedPrintingQuerySchema.safeParse({
      name,
      setCode: hints.setCode ?? null,
      collectorNumber: hints.collectorNumber ?? null,
    });
    if (!parsed.success)
      return Promise.resolve({
        status: "fail",
        data: { query: "invalid" },
      } satisfies ApiResponse<never>);
    const parameters = new URLSearchParams({ name: parsed.data.name });
    if (parsed.data.setCode !== null)
      parameters.set("setCode", parsed.data.setCode);
    if (parsed.data.collectorNumber !== null)
      parameters.set("collectorNumber", parsed.data.collectorNumber);
    return this.storePage(
      "/v1/cards/printings",
      bearer,
      printingPageSchema,
      (printing) => printing.id,
      after,
      signal,
      parameters,
    );
  }
  /** Discover published set labels, including sets with no qualified purchasable product. */
  sets(
    bearer: string,
    query = "",
    after: string | null = null,
    signal?: AbortSignal,
  ) {
    const parsed = catalogueQuerySchema.shape.query.safeParse(query);
    if (!parsed.success)
      return Promise.resolve<ApiResponse<z.infer<typeof setPageSchema>>>({
        status: "fail",
        data: { query: "invalid" },
      });
    return this.storePage(
      "/v1/sets",
      bearer,
      setPageSchema,
      (item) => item.id,
      after,
      signal,
      new URLSearchParams({ query: parsed.data }),
      40,
    );
  }
  async inventory(
    bearer: string,
    cursor: string | null = null,
    signal?: AbortSignal,
  ): Promise<ApiResponse<z.infer<typeof inventoryPageSchema>>> {
    if (cursor !== null && !identifierSchema.safeParse(cursor).success)
      return { status: "fail", data: { cursor: "invalid" } };
    const result = await this.request(
      `/v1/inventory?limit=100${cursor ? `&after=${cursor}` : ""}`,
      bearer,
      inventoryPageSchema,
      undefined,
      signal,
    );
    if (result.status === "success") {
      const expected =
        result.data.items.length === 100 ? result.data.items.at(-1)?.id : null;
      if (
        result.data.nextCursor !== expected ||
        (cursor && result.data.items.some((item) => item.id <= cursor))
      )
        return unavailable;
    }
    return result;
  }
  checkout(bearer: string, requestId: string, cosmeticId: string) {
    const parsed = checkoutInputSchema.safeParse({ requestId, cosmeticId });
    return parsed.success
      ? this.request("/v1/purchases", bearer, commandAckSchema, parsed.data)
      : Promise.resolve<ApiResponse<z.infer<typeof commandAckSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  /** Creates one deck with its resolved cards, once for each request ID. */
  importDeck(bearer: string, input: ImportDeck) {
    const parsed = importDeckSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/decks/import",
          bearer,
          importDeckAckSchema,
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof importDeckAckSchema>>>({
          status: "fail",
          data: { import: "invalid" },
        });
  }
  /** What became of an import, by its original body. */
  importDeckDisposition(bearer: string, input: ImportDeck) {
    const parsed = importDeckSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/decks/import/disposition",
          bearer,
          importDeckDispositionSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof importDeckDispositionSchema>>
        >({ status: "fail", data: { import: "invalid" } });
  }
  /** Fetches a public Moxfield or Archidekt deck link and normalizes it to deck list text. */
  resolveDeckLink(bearer: string, url: string) {
    const parsed = resolveDeckLinkRequestSchema.safeParse({ url });
    return parsed.success
      ? this.request(
          "/v1/decks/import/link",
          bearer,
          resolveDeckLinkResponseSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof resolveDeckLinkResponseSchema>>
        >({ status: "fail", data: { url: "unsupported" } });
  }
  /** A room this person is in, with its seats. Read whole: a room holds at most six. */
  roomDetail(
    bearer: string,
    expectedAccountId: string,
    roomId: string,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      !identifierSchema.safeParse(roomId).success
    )
      return Promise.resolve<ApiResponse<z.infer<typeof roomDetailSchema>>>({
        status: "fail",
        data: { room: "unavailable" },
      });
    return this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}?slotLimit=100`,
      bearer,
      roomDetailSchema.refine((detail) =>
        validRoomDetail(detail, expectedAccountId, roomId, null, 100),
      ),
      undefined,
      signal,
    );
  }
  /** Creates a room, chooses a deck in one, or leaves one, once per request ID. */
  roomCommand(bearer: string, input: RoomCommand) {
    const parsed = roomCommandSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/rooms/commands",
          bearer,
          commandAckSchema,
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof commandAckSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  roomCommandDisposition(bearer: string, input: RoomCommand) {
    const parsed = roomCommandSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/rooms/commands/disposition",
          bearer,
          roomCommandDispositionSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof roomCommandDispositionSchema>>
        >({ status: "fail", data: { request: "invalid" } });
  }
  /**
   * Ready, Not ready, force start or add an AI seat: each names the room and
   * the revision it was decided against, and answers with the new revision.
   */
  roomControl(
    bearer: string,
    roomId: string,
    action: RoomControl,
    input: { requestId: string; expectedRevision: string },
  ) {
    const parsed = revisionRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(roomId).success
      ? this.request(
          `/v1/rooms/${encodeURIComponent(roomId)}/${action}`,
          bearer,
          roomConfigurationAckSchema.refine((ack) => ack.resourceId === roomId),
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof roomConfigurationAckSchema>>
        >({ status: "fail", data: { request: "invalid" } });
  }
  roomControlDisposition(
    bearer: string,
    roomId: string,
    action: RoomControl,
    input: { requestId: string; expectedRevision: string },
  ) {
    const parsed = revisionRequestSchema.safeParse(input);
    const schema = ROOM_CONTROL_DISPOSITIONS[action];
    return parsed.success && identifierSchema.safeParse(roomId).success
      ? this.request(
          `/v1/rooms/${encodeURIComponent(roomId)}/${action}/disposition`,
          bearer,
          schema,
          parsed.data,
        )
      : Promise.resolve<ApiResponse<RoomControlDisposition>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  /** Prepares a new AI seat with a deck, or Random Deck when null. */
  bootstrapAi(
    bearer: string,
    slotId: string,
    input: z.infer<typeof bootstrapRequestSchema>,
  ) {
    const parsed = bootstrapRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(slotId).success
      ? this.request(
          `/v1/ai-slots/${encodeURIComponent(slotId)}/bootstrap`,
          bearer,
          bootstrapAckSchema,
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof bootstrapAckSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  bootstrapAiDisposition(
    bearer: string,
    slotId: string,
    input: z.infer<typeof bootstrapRequestSchema>,
  ) {
    const parsed = bootstrapRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(slotId).success
      ? this.request(
          `/v1/ai-slots/${encodeURIComponent(slotId)}/bootstrap/disposition`,
          bearer,
          bootstrapDispositionSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof bootstrapDispositionSchema>>
        >({ status: "fail", data: { request: "invalid" } });
  }
  /** Removes an AI seat, leaving its place open for a person. */
  removeAi(
    bearer: string,
    slotId: string,
    input: { requestId: string; expectedRevision: string },
  ) {
    const parsed = revisionRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(slotId).success
      ? this.request(
          `/v1/ai-slots/${encodeURIComponent(slotId)}/remove`,
          bearer,
          z.strictObject({ resourceId: identifierSchema }),
          parsed.data,
        )
      : Promise.resolve<ApiResponse<{ resourceId: string }>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  removeAiDisposition(
    bearer: string,
    slotId: string,
    input: { requestId: string; expectedRevision: string },
  ) {
    const parsed = revisionRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(slotId).success
      ? this.request(
          `/v1/ai-slots/${encodeURIComponent(slotId)}/remove/disposition`,
          bearer,
          removeAiDispositionSchema,
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof removeAiDispositionSchema>>>(
          { status: "fail", data: { request: "invalid" } },
        );
  }
  /** Sets an AI seat's tier (`normal` unlimited or `advanced` quota-metered). */
  setAiTier(
    bearer: string,
    slotId: string,
    input: z.infer<typeof setAiTierRequestSchema>,
  ) {
    const parsed = setAiTierRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(slotId).success
      ? this.request(
          `/v1/ai-slots/${encodeURIComponent(slotId)}/tier`,
          bearer,
          roomConfigurationAckSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof roomConfigurationAckSchema>>
        >({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  setAiTierDisposition(
    bearer: string,
    slotId: string,
    input: z.infer<typeof setAiTierRequestSchema>,
  ) {
    const parsed = setAiTierRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(slotId).success
      ? this.request(
          `/v1/ai-slots/${encodeURIComponent(slotId)}/tier/disposition`,
          bearer,
          setAiTierDispositionSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof setAiTierDispositionSchema>>
        >({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  /** Assigns a specific deck (or null for Random Deck) to an AI seat. */
  setAiSlotDeck(bearer: string, slotId: string, input: SetAiDeckRequest) {
    const parsed = setAiDeckRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(slotId).success
      ? this.request(
          `/v1/ai-slots/${encodeURIComponent(slotId)}/deck`,
          bearer,
          roomConfigurationAckSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof roomConfigurationAckSchema>>
        >({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  setAiSlotDeckDisposition(
    bearer: string,
    slotId: string,
    input: SetAiDeckRequest,
  ) {
    const parsed = setAiDeckRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(slotId).success
      ? this.request(
          `/v1/ai-slots/${encodeURIComponent(slotId)}/deck/disposition`,
          bearer,
          setAiDeckDispositionSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof setAiDeckDispositionSchema>>
        >({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  /** Reads AI slot statuses (tier, readiness, binding) for a room. */
  async roomAiStatus(
    bearer: string,
    expectedAccountId: string,
    roomId: string,
    signal?: AbortSignal,
  ) {
    if (!identifierSchema.safeParse(roomId).success) {
      return { status: "fail", data: { room: "invalid" } } as ApiResponse<
        z.infer<typeof aiStatusPageSchema>
      >;
    }
    const result = await this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}/ai`,
      bearer,
      aiStatusPageSchema,
      undefined,
      signal,
    );
    if (
      result.status === "success" &&
      !validAiStatusPage(result.data, expectedAccountId, roomId, null, 100)
    ) {
      return {
        status: "error",
        message: "Server returned inconsistent bot status.",
      } as ApiResponse<z.infer<typeof aiStatusPageSchema>>;
    }
    return result;
  }
  /** Reads the caller's daily Advanced AI allowance and UTC reset instant. */
  aiQuota(bearer: string, signal?: AbortSignal) {
    return this.request(
      "/v1/account/ai-quota",
      bearer,
      aiQuotaStatusSchema,
      undefined,
      signal,
    );
  }
  /** The table rules a room may use: Free-for-All and the like, with their seat ranges. */
  tableProfiles(
    bearer: string,
    expectedAccountId: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/table-profiles?limit=100",
      bearer,
      tableProfilePageSchema.refine(
        (page) => page.accountId === expectedAccountId,
      ),
      undefined,
      signal,
    );
  }
  /** The formats, seat counts and match lengths one table profile can be played at. */
  profileConfigurations(
    bearer: string,
    expectedAccountId: string,
    profileId: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/table-profiles/${encodeURIComponent(profileId)}/configurations?limit=100`,
      bearer,
      profileConfigurationPageSchema.refine(
        (page) =>
          page.accountId === expectedAccountId && page.profileId === profileId,
      ),
      undefined,
      signal,
    );
  }
  /** The host's view of a room's table rules, match length and teams. */
  roomConfiguration(
    bearer: string,
    expectedAccountId: string,
    roomId: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}/configuration`,
      bearer,
      hostRoomConfigurationSchema.refine((value) =>
        validHostRoomConfiguration(value, expectedAccountId, roomId),
      ),
      undefined,
      signal,
    );
  }
  configureRoom(bearer: string, roomId: string, input: ConfigureRoom) {
    const parsed = configureRoomSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(roomId).success
      ? this.request(
          `/v1/rooms/${encodeURIComponent(roomId)}/configuration`,
          bearer,
          roomConfigurationAckSchema.refine((ack) =>
            validRoomConfigurationAck(parsed.data, roomId, ack),
          ),
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof roomConfigurationAckSchema>>
        >({ status: "fail", data: { request: "invalid" } });
  }
  configureRoomDisposition(
    bearer: string,
    roomId: string,
    input: ConfigureRoom,
  ) {
    const parsed = configureRoomSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(roomId).success
      ? this.request(
          `/v1/rooms/${encodeURIComponent(roomId)}/configuration/disposition`,
          bearer,
          roomConfigurationDispositionSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof roomConfigurationDispositionSchema>>
        >({ status: "fail", data: { request: "invalid" } });
  }
  /** Another player's public name, for a lobby seat. */
  playerProfile(
    bearer: string,
    expectedAccountId: string,
    playerId: string,
    signal?: AbortSignal,
  ) {
    if (!identifierSchema.safeParse(playerId).success)
      return Promise.resolve<
        ApiResponse<z.infer<typeof publicProfileArtSchema>>
      >({ status: "fail", data: { player: "unavailable" } });
    return this.request(
      `/v1/players/${encodeURIComponent(playerId)}/profile`,
      bearer,
      publicProfileArtSchema.refine(
        (profile) =>
          profile.viewerAccountId === expectedAccountId &&
          profile.person.id === playerId,
      ),
      undefined,
      signal,
    );
  }
  createDeck(bearer: string, input: CreateDeck) {
    const parsed = createDeckSchema.safeParse(input);
    return parsed.success
      ? this.request("/v1/decks", bearer, commandAckSchema, parsed.data)
      : Promise.resolve<ApiResponse<z.infer<typeof commandAckSchema>>>({
          status: "fail",
          data: { deck: "invalid" },
        });
  }
  async deckCommandDisposition(bearer: string, input: DeckCommand) {
    const parsed = deckCommandSchema.safeParse(input);
    if (!parsed.success)
      return {
        status: "fail",
        data: { request: "invalid" },
      } satisfies ApiResponse<never>;
    const result = await this.request(
      "/v1/decks/commands/disposition",
      bearer,
      deckCommandDispositionSchema,
      parsed.data,
    );
    if (
      parsed.data.kind === "settings" &&
      result.status === "success" &&
      result.data.state === "accepted" &&
      result.data.response.data.resourceId !== parsed.data.command.deckId
    )
      return unavailable;
    return result;
  }
  saveDeck(bearer: string, input: SaveDeck) {
    const parsed = saveDeckSchema.safeParse(input);
    return parsed.success
      ? this.request(
          `/v1/decks/${parsed.data.deckId}/revisions`,
          bearer,
          commandAckSchema,
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof commandAckSchema>>>({
          status: "fail",
          data: { deck: "invalid" },
        });
  }
  async changeDeckSettings(bearer: string, input: ChangeDeckSettings) {
    const parsed = changeDeckSettingsSchema.safeParse(input);
    if (!parsed.success)
      return {
        status: "fail",
        data: { deck: "invalid" },
      } satisfies ApiResponse<never>;
    const result = await this.request(
      `/v1/decks/${parsed.data.deckId}/settings`,
      bearer,
      commandAckSchema,
      parsed.data,
    );
    if (
      result.status === "fail" &&
      result.data.body === "invalid" &&
      parsed.data.settings.facePrintingId !== undefined
    ) {
      const legacySettings = { ...parsed.data.settings };
      delete legacySettings.facePrintingId;
      const legacyBody = {
        ...parsed.data,
        settings: legacySettings,
      };
      const retry = await this.request(
        `/v1/decks/${parsed.data.deckId}/settings`,
        bearer,
        commandAckSchema,
        legacyBody,
      );
      return retry.status === "success" &&
        retry.data.resourceId !== parsed.data.deckId
        ? unavailable
        : retry;
    }
    return result.status === "success" &&
      result.data.resourceId !== parsed.data.deckId
      ? unavailable
      : result;
  }
  changeProfileDefaults(bearer: string, input: ChangeProfileDefaults) {
    const parsed = changeProfileDefaultsSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/account/defaults",
          bearer,
          commandAckSchema,
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof commandAckSchema>>>({
          status: "fail",
          data: { defaults: "invalid" },
        });
  }
  profileDefaultsDisposition(bearer: string, input: ChangeProfileDefaults) {
    const parsed = changeProfileDefaultsSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/account/defaults/disposition",
          bearer,
          profileDefaultsDispositionSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof profileDefaultsDispositionSchema>>
        >({ status: "fail", data: { request: "invalid" } });
  }
  /** Read an exact participant offer; the expected owner stays local. */
  trade(
    bearer: string,
    expectedAccountId: string,
    tradeId: string,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      !identifierSchema.safeParse(tradeId).success
    )
      return Promise.resolve<ApiResponse<z.infer<typeof ownedTradeSchema>>>({
        status: "fail",
        data: { trade: "unavailable" },
      });
    return this.request(
      `/v1/trades/${encodeURIComponent(tradeId)}`,
      bearer,
      ownedTradeSchema.refine(
        (value) =>
          value.accountId === expectedAccountId && value.trade.id === tradeId,
      ),
      undefined,
      signal,
    );
  }
  /** Read a public active listing or caller-participated history. */
  marketListing(
    bearer: string,
    expectedAccountId: string,
    listingId: string,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      !identifierSchema.safeParse(listingId).success
    )
      return Promise.resolve<ApiResponse<z.infer<typeof ownedListingSchema>>>({
        status: "fail",
        data: { listing: "unavailable" },
      });
    return this.request(
      `/v1/market/listings/${encodeURIComponent(listingId)}`,
      bearer,
      ownedListingSchema.refine(
        (value) =>
          value.accountId === expectedAccountId &&
          value.listing.id === listingId,
      ),
      undefined,
      signal,
    );
  }
  /** Read filtered caller history with the established UUID cursor. */
  trades(
    bearer: string,
    expectedAccountId: string,
    query: TradePageQuery = {},
    signal?: AbortSignal,
  ) {
    const parsed = tradePageQuerySchema.safeParse(query);
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      !parsed.success
    )
      return Promise.resolve<ApiResponse<z.infer<typeof tradePageSchema>>>({
        status: "fail",
        data: { query: "invalid" },
      });
    const parameters = new URLSearchParams();
    if (parsed.data.state) parameters.set("state", parsed.data.state);
    return this.storePage(
      "/v1/trades",
      bearer,
      tradePageSchema.refine(
        (page) =>
          page.accountId === expectedAccountId &&
          page.items.every(
            (item) => !parsed.data.state || item.state === parsed.data.state,
          ),
      ),
      (item) => item.id,
      parsed.data.after ?? null,
      signal,
      parameters,
      parsed.data.limit ?? EXCHANGE_PAGE_LIMIT,
    );
  }
  /** Read listed lots or caller history with exact bounded paging. */
  marketListings(
    bearer: string,
    expectedAccountId: string,
    query: MarketPageQuery = {},
    signal?: AbortSignal,
  ) {
    const parsed = marketPageQuerySchema.safeParse(query);
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      !parsed.success
    )
      return Promise.resolve<ApiResponse<z.infer<typeof listingPageSchema>>>({
        status: "fail",
        data: { query: "invalid" },
      });
    const owned = parsed.data.owned ?? false;
    const parameters = new URLSearchParams({ owned: String(owned) });
    return this.storePage(
      "/v1/market/listings",
      bearer,
      listingPageSchema.refine(
        (page) =>
          page.accountId === expectedAccountId &&
          page.items.every((item) =>
            owned
              ? item.isOwnListing || item.participant !== null
              : item.state === "listed",
          ),
      ),
      (item) => item.id,
      parsed.data.after ?? null,
      signal,
      parameters,
      parsed.data.limit ?? EXCHANGE_PAGE_LIMIT,
    );
  }
  /** Browse only qualified, executable products with published pricing. */
  packProducts(
    bearer: string,
    expectedAccountId: string,
    after: string | null = null,
    signal?: AbortSignal,
  ) {
    if (!identifierSchema.safeParse(expectedAccountId).success)
      return Promise.resolve<
        ApiResponse<z.infer<typeof packProductPageSchema>>
      >({ status: "fail", data: { account: "unavailable" } });
    return this.storePage(
      "/v1/packs/products",
      bearer,
      packProductPageSchema.refine(
        (page) => page.accountId === expectedAccountId,
      ),
      (item) => item.id,
      after,
      signal,
      new URLSearchParams(),
      PACK_PRODUCT_PAGE_LIMIT,
    );
  }
  /** Observe exact current terms; the purchase command still checks its policy/revision/total. */
  packQuote(
    bearer: string,
    expectedAccountId: string,
    recipeId: string,
    quantity = "1",
    signal?: AbortSignal,
  ) {
    if (
      ![expectedAccountId, recipeId].every(
        (id) => identifierSchema.safeParse(id).success,
      ) ||
      !packQuantitySchema.safeParse(quantity).success
    )
      return Promise.resolve<ApiResponse<z.infer<typeof ownedPackQuoteSchema>>>(
        { status: "fail", data: { quote: "invalid" } },
      );
    return this.request(
      `/v1/packs/products/${encodeURIComponent(recipeId)}/quote?quantity=${quantity}`,
      bearer,
      ownedPackQuoteSchema.refine(
        (value) =>
          value.accountId === expectedAccountId &&
          value.quote.recipeId === recipeId &&
          value.quote.quantity === quantity,
      ),
      undefined,
      signal,
    );
  }
  packOutcome(
    bearer: string,
    expectedAccountId: string,
    opened: string,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      !identifierSchema.safeParse(opened).success
    )
      return Promise.resolve<
        ApiResponse<z.infer<typeof ownedPackOutcomeSchema>>
      >({ status: "fail", data: { pack: "unavailable" } });
    return this.request(
      `/v1/packs/openings/${encodeURIComponent(opened)}`,
      bearer,
      ownedPackOutcomeSchema.refine(
        (value) =>
          value.accountId === expectedAccountId && value.outcome.id === opened,
      ),
      undefined,
      signal,
    );
  }
  /**
   * The caller's own profile art and supporter entitlement. A response for any
   * other account is treated as unavailable, never as this account's.
   */
  async ownProfile(
    bearer: string,
    expectedAccountId: string,
    signal?: AbortSignal,
  ): Promise<ApiResponse<z.infer<typeof ownProfileArtSchema>>> {
    const result = await this.request(
      "/v1/account/profile",
      bearer,
      ownProfileArtSchema,
      undefined,
      signal,
    );
    if (
      result.status === "success" &&
      !validOwnProfileArt(result.data, expectedAccountId)
    )
      return unavailable;
    return result;
  }
  /** Issue a private, same-session Patreon benefit association; caller owns opening the returned URL. */
  patreonStart(
    bearer: string,
    expectedAccountId: string,
    input: PatreonLinkRequest,
    signal?: AbortSignal,
  ) {
    const parsed = patreonLinkRequestSchema.safeParse(input);
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      !parsed.success
    )
      return Promise.resolve<
        ApiResponse<z.infer<typeof patreonLinkStartSchema>>
      >({ status: "fail", data: { request: "invalid" } });
    return this.request(
      "/v1/account/patreon/start",
      bearer,
      patreonLinkStartSchema.refine(
        (value) =>
          value.accountId === expectedAccountId &&
          value.requestId === parsed.data.requestId &&
          patreonAuthorizationState(
            value.authorizationUrl,
            parsed.data.stateKey,
          ),
      ),
      parsed.data,
      signal,
    );
  }
  /** Complete exactly this callback; repeated/spent claims never authorize another code exchange. */
  patreonComplete(
    bearer: string,
    expectedAccountId: string,
    input: PatreonCompleteRequest,
    signal?: AbortSignal,
  ) {
    const parsed = patreonCompleteRequestSchema.safeParse(input);
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      !parsed.success
    )
      return Promise.resolve<
        ApiResponse<z.infer<typeof patreonLinkStatusSchema>>
      >({ status: "fail", data: { request: "invalid" } });
    return this.request(
      "/v1/account/patreon/complete",
      bearer,
      patreonLinkStatusSchema.refine(
        (value) =>
          value.accountId === expectedAccountId &&
          value.requestId === parsed.data.requestId,
      ),
      parsed.data,
      signal,
    );
  }
  /** Explicit flow observation, available even when provider credentials have been removed. */
  patreonStatus(
    bearer: string,
    expectedAccountId: string,
    input: PatreonLinkRequest,
    signal?: AbortSignal,
  ) {
    const parsed = patreonLinkRequestSchema.safeParse(input);
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      !parsed.success
    )
      return Promise.resolve<
        ApiResponse<z.infer<typeof patreonLinkStatusSchema>>
      >({ status: "fail", data: { request: "invalid" } });
    return this.request(
      "/v1/account/patreon/status",
      bearer,
      patreonLinkStatusSchema.refine(
        (value) =>
          value.accountId === expectedAccountId &&
          value.requestId === parsed.data.requestId,
      ),
      parsed.data,
      signal,
    );
  }
  /** Explicitly prepare retained-source evidence; GET preflight remains necessary afterward. */
  preparePredictionSource(
    bearer: string,
    expectedAccountId: string,
    printingId: string,
    signal?: AbortSignal,
  ) {
    if (
      ![expectedAccountId, printingId].every(
        (id) => identifierSchema.safeParse(id).success,
      )
    )
      return Promise.resolve<
        ApiResponse<z.infer<typeof predictionSourcePreparationSchema>>
      >({
        status: "fail",
        data: { printing: "unavailable" },
      });
    return this.request(
      `/v1/predictions/printings/${printingId}/source`,
      bearer,
      predictionSourcePreparationSchema.refine(
        (value) =>
          value.accountId === expectedAccountId &&
          value.printingId === printingId,
      ),
      {},
      signal,
    );
  }
  /** Read currently usable exact-printing evidence; never creates or fetches a source probe. */
  predictionPublicationSource(
    bearer: string,
    expectedAccountId: string,
    printingId: string,
    signal?: AbortSignal,
  ) {
    if (
      ![expectedAccountId, printingId].every(
        (id) => identifierSchema.safeParse(id).success,
      )
    )
      return Promise.resolve<
        ApiResponse<z.infer<typeof ownedPredictionPublicationSourceSchema>>
      >({ status: "fail", data: { printing: "unavailable" } });
    return this.request(
      `/v1/predictions/printings/${printingId}/source`,
      bearer,
      ownedPredictionPublicationSourceSchema.refine(
        (value) =>
          value.accountId === expectedAccountId &&
          value.source.printingId === printingId,
      ),
      undefined,
      signal,
    );
  }
  /** Anonymous public terms/depth scoped to the original caller, never an actor-selected read. */
  predictionMarket(
    bearer: string,
    expectedAccountId: string,
    marketId: string,
    signal?: AbortSignal,
  ) {
    if (
      ![expectedAccountId, marketId].every(
        (id) => identifierSchema.safeParse(id).success,
      )
    )
      return Promise.resolve<
        ApiResponse<z.infer<typeof ownedPredictionMarketSchema>>
      >({ status: "fail", data: { market: "unavailable" } });
    return this.request(
      `/v1/predictions/markets/${marketId}`,
      bearer,
      ownedPredictionMarketSchema.refine(
        (value) =>
          value.accountId === expectedAccountId &&
          value.market.terms.id === marketId,
      ),
      undefined,
      signal,
    );
  }
  /** Browse exact market terms without embedding private orders or positions. */
  predictionMarkets(
    bearer: string,
    expectedAccountId: string,
    after: string | null = null,
    signal?: AbortSignal,
  ) {
    if (!identifierSchema.safeParse(expectedAccountId).success)
      return Promise.resolve<
        ApiResponse<z.infer<typeof predictionMarketPageSchema>>
      >({ status: "fail", data: { account: "unavailable" } });
    return this.storePage(
      "/v1/predictions/markets",
      bearer,
      predictionMarketPageSchema.refine(
        (value) => value.accountId === expectedAccountId,
      ),
      (item) => item.id,
      after,
      signal,
      new URLSearchParams(),
      50,
    );
  }
  /** Read caller-owned orders only; an optional market filter cannot select another owner. */
  predictionOrders(
    bearer: string,
    expectedAccountId: string,
    marketId: string | null = null,
    after: string | null = null,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      (marketId !== null && !identifierSchema.safeParse(marketId).success)
    )
      return Promise.resolve<
        ApiResponse<z.infer<typeof predictionOrderPageSchema>>
      >({ status: "fail", data: { query: "invalid" } });
    return this.storePage(
      "/v1/predictions/orders",
      bearer,
      predictionOrderPageSchema.refine(
        (value) =>
          value.accountId === expectedAccountId &&
          value.items.every(
            (item) => marketId === null || item.marketId === marketId,
          ),
      ),
      (item) => item.id,
      after,
      signal,
      new URLSearchParams(marketId ? { marketId } : {}),
      50,
    );
  }
  /** Read immutable filled positions; this method cannot sell or cancel a filled unit. */
  predictionPositions(
    bearer: string,
    expectedAccountId: string,
    marketId: string | null = null,
    after: string | null = null,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      (marketId !== null && !identifierSchema.safeParse(marketId).success)
    )
      return Promise.resolve<
        ApiResponse<z.infer<typeof predictionPositionPageSchema>>
      >({ status: "fail", data: { query: "invalid" } });
    return this.storePage(
      "/v1/predictions/positions",
      bearer,
      predictionPositionPageSchema.refine(
        (value) =>
          value.accountId === expectedAccountId &&
          value.items.every(
            (item) => marketId === null || item.marketId === marketId,
          ),
      ),
      (item) => item.id,
      after,
      signal,
      new URLSearchParams(marketId ? { marketId } : {}),
      50,
    );
  }
  /** Submit immutable prediction terms; no actor, hold, payout or outcome is accepted. */
  predictionCommand(bearer: string, input: PredictionCommand) {
    const parsed = predictionCommandSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/predictions/commands",
          bearer,
          commandAckSchema.refine((ack) =>
            predictionAckMatches(parsed.data, ack.resourceId),
          ),
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof commandAckSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  /** Recover the exact original commitment without creating a replacement order. */
  predictionCommandDisposition(bearer: string, input: PredictionCommand) {
    const parsed = predictionCommandSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/predictions/commands/disposition",
          bearer,
          predictionCommandDispositionSchema.refine(
            (value) =>
              value.state !== "accepted" ||
              predictionAckMatches(parsed.data, value.response.data.resourceId),
          ),
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof predictionCommandDispositionSchema>>
        >({ status: "fail", data: { request: "invalid" } });
  }
  economyCommand(bearer: string, input: EconomyCommand) {
    const parsed = economyCommandSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/economy/commands",
          bearer,
          commandAckSchema.refine((ack) =>
            economyAckMatches(parsed.data, ack.resourceId),
          ),
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof commandAckSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  economyCommandDisposition(bearer: string, input: EconomyCommand) {
    const parsed = economyCommandSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/economy/commands/disposition",
          bearer,
          economyCommandDispositionSchema.refine(
            (value) =>
              value.state !== "accepted" ||
              economyAckMatches(parsed.data, value.response.data.resourceId),
          ),
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof economyCommandDispositionSchema>>
        >({ status: "fail", data: { request: "invalid" } });
  }
  socialCommand(bearer: string, input: SocialCommand) {
    const parsed = socialCommandSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/social/commands",
          bearer,
          commandAckSchema.refine(
            (ack) =>
              parsed.data.kind !== "block" ||
              ack.resourceId === parsed.data.command.otherAccountId,
          ),
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof commandAckSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  markDirectRead(bearer: string, input: MarkDirectRead) {
    const parsed = markDirectReadSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/social/read",
          bearer,
          commandAckSchema.refine(
            (ack) => ack.resourceId === parsed.data.conversationId,
          ),
          parsed.data,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof commandAckSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }
  directReadDisposition(bearer: string, input: MarkDirectRead) {
    const parsed = markDirectReadSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/social/read/disposition",
          bearer,
          directReadDispositionSchema.refine(
            (value) =>
              value.state !== "accepted" ||
              value.response.data.resourceId === parsed.data.conversationId,
          ),
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof directReadDispositionSchema>>
        >({ status: "fail", data: { request: "invalid" } });
  }
  socialCommandDisposition(bearer: string, input: SocialCommand) {
    const parsed = socialCommandSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/social/commands/disposition",
          bearer,
          socialCommandDispositionSchema.refine(
            (disposition) =>
              parsed.data.kind !== "block" ||
              disposition.state !== "accepted" ||
              disposition.response.data.resourceId ===
                parsed.data.command.otherAccountId,
          ),
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof socialCommandDispositionSchema>>
        >({ status: "fail", data: { request: "invalid" } });
  }
  socialStatus(
    bearer: string,
    expectedAccountId: string,
    personId: string | null = null,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      (personId !== null && !identifierSchema.safeParse(personId).success)
    )
      return Promise.resolve({
        status: "fail",
        data: { query: "invalid" },
      } satisfies ApiResponse<never>);
    const query =
      personId === null ? "" : `?${new URLSearchParams({ personId })}`;
    return this.request(
      `/v1/social/status${query}`,
      bearer,
      socialStatusSchema.refine(
        (status) =>
          status.accountId === expectedAccountId &&
          status.personId === personId,
      ),
      undefined,
      signal,
    );
  }
  socialDirectory(
    bearer: string,
    expectedAccountId: string,
    query: string,
    after: string | null = null,
    signal?: AbortSignal,
  ) {
    return this.socialPeople(bearer, expectedAccountId, query, after, signal);
  }
  socialThreads(
    bearer: string,
    expectedAccountId: string,
    after: string | null = null,
    signal?: AbortSignal,
  ) {
    return this.socialPeople(bearer, expectedAccountId, null, after, signal);
  }
  private async socialPeople(
    bearer: string,
    expectedAccountId: string,
    query: string | null,
    after: string | null,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      (query !== null && !socialDirectoryQuerySchema.safeParse(query).success)
    )
      return {
        status: "fail",
        data: { query: "invalid" },
      } satisfies ApiResponse<never>;
    const literal = query
      ?.replace(/^ +| +$/g, "")
      .replace(/[A-Z]/g, (letter) => letter.toLowerCase());
    return this.storePage(
      query === null ? "/v1/social/threads" : "/v1/social/people",
      bearer,
      socialPeoplePageSchema.refine(
        (page) =>
          page.accountId === expectedAccountId &&
          (literal === undefined ||
            page.items.every(
              (person) =>
                !person.isDeleted &&
                person.username.toLowerCase().includes(literal),
            )),
      ),
      (person) => person.id,
      after,
      signal,
      query === null ? undefined : new URLSearchParams({ query }),
    );
  }
  directMessages(
    bearer: string,
    expectedAccountId: string,
    conversationId: string,
    before: MessageCursor | null = null,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(expectedAccountId).success ||
      !identifierSchema.safeParse(conversationId).success ||
      (before !== null && !messageCursorSchema.safeParse(before).success)
    )
      return Promise.resolve({
        status: "fail",
        data: { query: "invalid" },
      } satisfies ApiResponse<never>);
    const query = new URLSearchParams({
      limit: String(DIRECT_MESSAGE_PAGE_LIMIT),
    });
    if (before) {
      query.set("beforeAt", before.sentAt);
      query.set("beforeId", before.id);
    }
    return this.request(
      `/v1/social/conversations/${conversationId}/messages?${query}`,
      bearer,
      directMessagePageSchema.refine(
        (page) =>
          page.accountId === expectedAccountId &&
          page.conversationId === conversationId &&
          (page.items.length === DIRECT_MESSAGE_PAGE_LIMIT) ===
            (page.nextCursor !== null) &&
          (before === null ||
            page.items.every((message) =>
              messagePositionBefore(message, before),
            )),
      ),
      undefined,
      signal,
    );
  }
  async deck(bearer: string, deckId: string, signal?: AbortSignal) {
    if (!identifierSchema.safeParse(deckId).success)
      return {
        status: "fail",
        data: { deck: "invalid" },
      } satisfies ApiResponse<never>;
    const result = await this.request(
      `/v1/decks/${deckId}`,
      bearer,
      deckDetailSchema,
      undefined,
      signal,
    );
    if (result.status === "success" && result.data.deck.id !== deckId)
      return unavailable;
    return result;
  }
  formats(bearer: string, after: string | null = null, signal?: AbortSignal) {
    return this.storePage(
      "/v1/formats",
      bearer,
      deckFormatPageSchema,
      (format) => format.id,
      after,
      signal,
    );
  }
  async purchase(bearer: string, id: string, signal?: AbortSignal) {
    if (!identifierSchema.safeParse(id).success)
      return {
        status: "fail",
        data: { purchase: "invalid" },
      } satisfies ApiResponse<never>;
    const result = await this.request(
      `/v1/purchases/${id}`,
      bearer,
      purchaseSchema,
      undefined,
      signal,
    );
    if (result.status === "success" && result.data.purchaseId !== id)
      return unavailable;
    return result;
  }

  // -------------------------------------------------------------------------
  // Live gameplay, match history, replays & opening/between-game choices
  // -------------------------------------------------------------------------
  async gameView(
    bearer: string,
    gameId: string,
    contextId: string,
    signal?: AbortSignal,
  ): Promise<ApiResponse<PlayerSnapshot>> {
    const result = await this.request(
      `/v1/games/${encodeURIComponent(gameId)}/view`,
      bearer,
      playerViewSchema,
      { gameId, contextId },
      signal,
    );
    return result.status === "success"
      ? { status: "success", data: result.data.snapshot }
      : result;
  }

  gameChoices(
    bearer: string,
    request: PlayerChoiceQuery,
    text: string,
    signal: AbortSignal,
  ) {
    return this.request(
      `/v1/games/${encodeURIComponent(request.basis.gameId)}/choices`,
      bearer,
      playerChoicePageSchema,
      { request, text },
      signal,
    );
  }

  async spectatorGameView(
    bearer: string,
    gameId: string,
    contextId: string,
    everyHand = false,
    signal?: AbortSignal,
  ): Promise<ApiResponse<PlayerSnapshot>> {
    const result = await this.request(
      `/v1/games/${encodeURIComponent(gameId)}/spectator-view`,
      bearer,
      playerViewSchema,
      { gameId, contextId, everyHand },
      signal,
    );
    return result.status === "success"
      ? { status: "success", data: result.data.snapshot }
      : result;
  }

  developerCards(
    bearer: string,
    gameId: string,
    request: { contextId: string; query: string; random: boolean },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/games/${encodeURIComponent(gameId)}/developer`,
      bearer,
      developerCardsSchema,
      request,
      signal,
    );
  }

  gameCommand(
    bearer: string,
    gameId: string,
    command: PlayerCommand,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/games/${encodeURIComponent(gameId)}/commands`,
      bearer,
      playerCommandResponseSchema,
      command,
      signal,
      undefined,
      15000,
      {
        Accept:
          "application/vnd.spellwake.command-view+json, application/json",
      },
    );
  }

  async gameCastBatch(
    bearer: string,
    gameId: string,
    commands: readonly PlayerCommand[],
    signal?: AbortSignal,
  ): Promise<ApiResponse<PlayerCommandResponse> | { status: "unsupported" }> {
    if (bearer.length < 1 || bearer.length > 16384 || /\s/.test(bearer)) {
      return { status: "fail", data: { session: "unauthorized" } };
    }
    try {
      const response = await this.transport(
        `${this.origin}/v1/games/${encodeURIComponent(gameId)}/cast-batch`,
        {
          method: "POST",
          headers: {
            Authorization: `Bearer ${bearer}`,
            "Content-Type": "application/json",
            Accept:
              "application/vnd.spellwake.command-view+json, application/json",
          },
          body: JSON.stringify({ commands }),
          signal: signal
            ? AbortSignal.any([signal, AbortSignal.timeout(20000)])
            : AbortSignal.timeout(20000),
          credentials: "omit",
          redirect: "error",
          cache: "no-store",
          referrerPolicy: "no-referrer",
        },
      );
      let raw: unknown;
      try {
        raw = await boundedJson(response);
      } catch {
        // Older API servers without /cast-batch respond with an empty 404/405 body.
        if (response.status === 404 || response.status === 405) {
          return { status: "unsupported" };
        }
        return unavailable;
      }
      const parsed = apiResponseSchema(playerCommandResponseSchema).safeParse(raw);
      if (!parsed.success) {
        if (response.status === 404 || response.status === 405) {
          return { status: "unsupported" };
        }
        return unavailable;
      }
      if (parsed.data.status === "success" && !response.ok) return unavailable;
      return parsed.data;
    } catch {
      if (!signal?.aborted) {
        console.warn("application_api code=cast_batch_unavailable");
      }
      return unavailable;
    }
  }

  async gameStream(
    bearer: string,
    gameId: string,
    contextId: string,
    cursor: PlayerCursor | null,
    onFrame: (frame: PlayerStreamFrame) => void,
    signal?: AbortSignal,
    onKeepalive?: () => void,
  ): Promise<ApiResponse<{ closed: true }>> {
    if (bearer.length < 1 || bearer.length > 16384 || /\s/.test(bearer)) {
      return { status: "fail", data: { session: "unauthorized" } };
    }
    try {
      const response = await this.transport(
        `${this.origin}/v1/games/${encodeURIComponent(gameId)}/stream`,
        {
          method: "POST",
          headers: {
            Authorization: `Bearer ${bearer}`,
            "Content-Type": "application/json",
            Accept: "text/event-stream",
          },
          body: JSON.stringify({ gameId, contextId, cursor }),
          ...(signal ? { signal } : {}),
          credentials: "omit",
          redirect: "error",
          cache: "no-store",
          referrerPolicy: "no-referrer",
        },
      );
      if (!response.ok || !response.body) {
        const parsed = apiResponseSchema(z.unknown()).safeParse(
          await boundedJson(response),
        );
        return parsed.success && parsed.data.status !== "success"
          ? parsed.data
          : unavailable;
      }
      const reader = response.body.getReader();
      const decoder = new TextDecoder();
      let buffer = "";
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        let boundary = buffer.indexOf("\n\n");
        while (boundary !== -1) {
          const chunk = buffer.slice(0, boundary).trim();
          buffer = buffer.slice(boundary + 2);
          if (chunk === ": keepalive") {
            onKeepalive?.();
          } else if (chunk.startsWith("data:")) {
            const raw = chunk.slice(5).trim();
            const envelope = apiResponseSchema(
              playerStreamFrameSchema,
            ).safeParse(JSON.parse(raw));
            if (envelope.success) {
              if (envelope.data.status === "success") {
                onFrame(envelope.data.data);
              } else {
                await reader.cancel();
                return envelope.data;
              }
            }
          }
          boundary = buffer.indexOf("\n\n");
        }
      }
      return { status: "success", data: { closed: true } };
    } catch {
      return unavailable;
    }
  }

  gameReconnect(
    bearer: string,
    request: PlayerReconnectRequest,
    signal?: AbortSignal,
  ) {
    const parsed = playerReconnectRequestSchema.safeParse(request);
    return parsed.success
      ? this.request(
          `/v1/games/${encodeURIComponent(parsed.data.receipts.gameId)}/reconnect`,
          bearer,
          playerReconnectSchema,
          parsed.data,
          signal,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof playerReconnectSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }

  /** A page of a game's history for the player's own seat, read from its start or from a cursor. */
  gameHistory(bearer: string, query: PlayerHistoryQuery, signal?: AbortSignal) {
    const parsed = playerHistoryQuerySchema.safeParse(query);
    return parsed.success
      ? this.request(
          `/v1/games/${encodeURIComponent(parsed.data.gameId)}/history`,
          bearer,
          playerHistoryPageSchema,
          parsed.data,
          signal,
          undefined,
          // The service can take over a minute to verify a long game's event page.
          120_000,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof playerHistoryPageSchema>>>({
          status: "fail",
          data: { query: "invalid" },
        });
  }

  /** The table as it stood after one event of a game, from a seat or with every hand. */
  gameReplay(
    bearer: string,
    request: PlayerReplayRequest,
    signal?: AbortSignal,
  ) {
    const parsed = playerReplayRequestSchema.safeParse(request);
    return parsed.success
      ? this.request(
          `/v1/games/${encodeURIComponent(parsed.data.gameId)}/replay`,
          bearer,
          playerReplayFrameSchema,
          parsed.data,
          signal,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof playerReplayFrameSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }

  gameReceipts(
    bearer: string,
    query: PlayerReceiptQuery,
    signal?: AbortSignal,
  ) {
    const parsed = playerReceiptQuerySchema.safeParse(query);
    return parsed.success
      ? this.request(
          `/v1/games/${encodeURIComponent(parsed.data.gameId)}/receipts`,
          bearer,
          playerReceiptsResponseSchema,
          parsed.data,
          signal,
        )
      : Promise.resolve<ApiResponse<{ receipts: PlayerReceipt[] }>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }

  gameOpeningChoice(
    bearer: string,
    gameId: string,
    input: {
      gameId: string;
      playFirst?: boolean | null;
      priorChooserSeatId?: string | null;
      firstSeatId?: string | null;
    },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/games/${encodeURIComponent(gameId)}/opening-choice`,
      bearer,
      openingChoiceResponseSchema,
      input,
      signal,
    );
  }

  betweenGameReply(
    bearer: string,
    input: Record<string, unknown>,
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/between-game/replies",
      bearer,
      z.record(z.string(), z.unknown()),
      input,
      signal,
    );
  }

  betweenGameReplyDisposition(
    bearer: string,
    input: Record<string, unknown>,
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/between-game/replies/disposition",
      bearer,
      z.record(z.string(), z.unknown()),
      input,
      signal,
    );
  }

  matches(
    bearer: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/matches?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  matchDetail(bearer: string, matchId: string, signal?: AbortSignal) {
    return this.request(
      `/v1/matches/${encodeURIComponent(matchId)}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  matchGames(
    bearer: string,
    matchId: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/matches/${encodeURIComponent(matchId)}/games?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  matchSeats(
    bearer: string,
    matchId: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/matches/${encodeURIComponent(matchId)}/seats?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  matchDecisions(
    bearer: string,
    matchId: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/matches/${encodeURIComponent(matchId)}/decisions?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  matchChat(
    bearer: string,
    matchId: string,
    before?: MessageCursor | null,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: "16" });
    if (before) {
      q.set("beforeAt", before.sentAt);
      q.set("beforeId", before.id);
    }
    return this.request(
      `/v1/matches/${encodeURIComponent(matchId)}/chat?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  sendMatchChat(
    bearer: string,
    matchId: string,
    input: { requestId: string; body: string },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/matches/${encodeURIComponent(matchId)}/chat/messages`,
      bearer,
      commandAckSchema,
      input,
      signal,
    );
  }

  // -------------------------------------------------------------------------
  // League, progression, matchmaking, quests & supply ballot
  // -------------------------------------------------------------------------
  ranks(
    bearer: string,
    opts?: {
      formatId?: string;
      seasonId?: string;
      after?: string;
      limit?: number;
    },
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams();
    if (opts?.formatId) q.set("formatId", opts.formatId);
    if (opts?.seasonId) q.set("seasonId", opts.seasonId);
    if (opts?.after) q.set("after", opts.after);
    if (opts?.limit) q.set("limit", String(opts.limit));
    const qs = q.toString();
    return this.request(
      `/v1/ranks${qs ? `?${qs}` : ""}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  seasons(
    bearer: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/seasons?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  quests(
    bearer: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/quests?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  syncQuests(
    bearer: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/quests/sync?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      {},
      signal,
    );
  }

  onboarding(bearer: string, signal?: AbortSignal) {
    return this.request(
      "/v1/onboarding",
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  claimStarterDeck(
    bearer: string,
    colors: readonly [string, string],
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/onboarding/starter-deck",
      bearer,
      z.record(z.string(), z.unknown()),
      { colors },
      signal,
    );
  }

  saveOnboardingReferral(
    bearer: string,
    input: { howHeard?: string | null; detail?: string | null },
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/onboarding/referral",
      bearer,
      z.record(z.string(), z.unknown()),
      input,
      signal,
    );
  }

  rerollQuest(
    bearer: string,
    input: { requestId: string; assignmentId: string },
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/quests/reroll",
      bearer,
      z.record(z.string(), z.unknown()),
      input,
      signal,
    );
  }

  dailyWins(
    bearer: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/daily-wins?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  competitiveResults(
    bearer: string,
    opts?: {
      formatId?: string;
      seasonId?: string;
      after?: string;
      limit?: number;
    },
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams();
    if (opts?.formatId) q.set("formatId", opts.formatId);
    if (opts?.seasonId) q.set("seasonId", opts.seasonId);
    if (opts?.after) q.set("after", opts.after);
    if (opts?.limit) q.set("limit", String(opts.limit));
    const qs = q.toString();
    return this.request(
      `/v1/competitive-results${qs ? `?${qs}` : ""}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  queueState(
    bearer: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
    intentId?: string | null,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    if (intentId) q.set("intentId", intentId);
    return this.request(
      `/v1/queue?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  enqueueMatchmaking(
    bearer: string,
    input: Record<string, unknown>,
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/queue",
      bearer,
      z.record(z.string(), z.unknown()),
      input,
      signal,
    );
  }

  cancelMatchmaking(
    bearer: string,
    entryId: string,
    input: { requestId: string },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/queue/${encodeURIComponent(entryId)}/cancel`,
      bearer,
      commandAckSchema,
      input,
      signal,
    );
  }

  seasonBallot(
    bearer: string,
    seasonId: string,
    signal?: AbortSignal,
    after?: string | null,
    limit?: number,
  ) {
    const q = new URLSearchParams();
    if (after) q.set("after", after);
    if (limit !== undefined) q.set("limit", String(limit));
    const qs = q.toString();
    return this.request(
      `/v1/seasons/${encodeURIComponent(seasonId)}/ballot${qs ? `?${qs}` : ""}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  replaceSeasonBallot(
    bearer: string,
    seasonId: string,
    input: Record<string, unknown>,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/seasons/${encodeURIComponent(seasonId)}/ballot`,
      bearer,
      z.record(z.string(), z.unknown()),
      input,
      signal,
    );
  }

  leagueLeaderboard(
    bearer: string,
    opts?: {
      formatId?: string;
      seasonId?: string;
      offset?: number;
      limit?: number;
    },
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams();
    if (opts?.formatId) q.set("formatId", opts.formatId);
    if (opts?.seasonId) q.set("seasonId", opts.seasonId);
    if (opts?.offset !== undefined) q.set("offset", String(opts.offset));
    if (opts?.limit !== undefined) q.set("limit", String(opts.limit));
    const qs = q.toString();
    return this.request(
      `/v1/league/leaderboard${qs ? `?${qs}` : ""}`,
      bearer,
      leaderboardPageSchema,
      undefined,
      signal,
    );
  }

  playerPublicSummary(bearer: string, playerId: string, signal?: AbortSignal) {
    return this.request(
      `/v1/players/${encodeURIComponent(playerId)}/summary`,
      bearer,
      playerPublicSummarySchema,
      undefined,
      signal,
    );
  }

  // -------------------------------------------------------------------------
  // Profile, badge, Patreon & billing
  // -------------------------------------------------------------------------
  updateProfileArt(
    bearer: string,
    input: {
      requestId: string;
      expected: unknown;
      cardArtProfile: unknown;
    },
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/account/profile",
      bearer,
      commandAckSchema,
      input,
      signal,
    );
  }

  setProfileBadge(bearer: string, badge: string | null, signal?: AbortSignal) {
    return this.request(
      "/v1/account/profile/badge",
      bearer,
      profileBadgeResultSchema,
      { badge },
      signal,
    );
  }

  patreonAccountStatus(bearer: string, signal?: AbortSignal) {
    return this.request(
      "/v1/account/patreon",
      bearer,
      patreonAccountStatusSchema,
      undefined,
      signal,
    );
  }

  createBillingPortalSession(
    bearer: string,
    returnUrl: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/billing/portal",
      bearer,
      billingPortalSessionSchema,
      { returnUrl },
      signal,
    );
  }

  // -------------------------------------------------------------------------
  // Rich catalogue, decks & cosmetics
  // -------------------------------------------------------------------------
  cardMetadata(
    bearer: string,
    input: { printingIds?: string[]; definitionIds?: string[] },
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/catalogue/metadata",
      bearer,
      cardMetadataBatchSchema,
      input,
      signal,
    );
  }

  searchCardsRich(
    bearer: string,
    opts?: {
      query?: string;
      formatId?: string;
      rarity?: string;
      setId?: string;
      after?: string;
      limit?: number;
      uniqueCards?: boolean;
    },
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams();
    if (opts?.query) q.set("query", opts.query);
    if (opts?.formatId) q.set("formatId", opts.formatId);
    if (opts?.rarity) q.set("rarity", opts.rarity);
    if (opts?.setId) q.set("setId", opts.setId);
    if (opts?.after) q.set("after", opts.after);
    if (opts?.limit !== undefined) q.set("limit", String(opts.limit));
    if (opts?.uniqueCards) q.set("uniqueCards", "true");
    const qs = q.toString();
    return this.request(
      `/v1/catalogue/cards${qs ? `?${qs}` : ""}`,
      bearer,
      richCardSearchPageSchema,
      undefined,
      signal,
    );
  }

  deleteDeck(
    bearer: string,
    deckId: string,
    requestId?: string,
    signal?: AbortSignal,
  ) {
    const qs = requestId ? `?requestId=${encodeURIComponent(requestId)}` : "";
    return this.request(
      `/v1/decks/${encodeURIComponent(deckId)}${qs}`,
      bearer,
      commandAckSchema,
      undefined,
      signal,
      "DELETE",
    );
  }

  duplicateDeck(
    bearer: string,
    deckId: string,
    input: { requestId?: string; name?: string } = {},
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/decks/${encodeURIComponent(deckId)}/duplicate`,
      bearer,
      duplicateDeckAckSchema,
      input,
      signal,
    );
  }

  startKofi(bearer: string, input: z.infer<typeof kofiStartSchema>) {
    return this.request(
      "/v1/cosmetics/kofi/start",
      bearer,
      kofiCheckoutSchema,
      kofiStartSchema.parse(input),
    );
  }

  claimKofi(
    bearer: string,
    input: z.infer<typeof kofiClaimSchema>,
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/cosmetics/kofi/claim",
      bearer,
      kofiClaimResultSchema,
      kofiClaimSchema.parse(input),
      signal,
    );
  }

  cosmeticsRich(
    bearer: string,
    opts?: {
      kind?:
        | "back"
        | "sleeve"
        | "dice"
        | "playmat"
        | "pet"
        | "card_effect"
        | "sleeve_effect"
        | "playmat_effect";
      after?: string;
      limit?: number;
    },
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams();
    if (opts?.kind) q.set("kind", opts.kind);
    if (opts?.after) q.set("after", opts.after);
    if (opts?.limit !== undefined) q.set("limit", String(opts.limit));
    const qs = q.toString();
    return this.request(
      `/v1/cosmetics/catalogue${qs ? `?${qs}` : ""}`,
      bearer,
      richCosmeticPageSchema,
      undefined,
      signal,
    );
  }

  // -------------------------------------------------------------------------
  // Market search, bilateral live trade rooms & predictions search/one-bet
  // -------------------------------------------------------------------------
  marketSearch(
    bearer: string,
    opts?: {
      search?: string;
      kind?: "card" | "pack" | "coin";
      rarity?: string;
      minPrice?: number;
      maxPrice?: number;
      owned?: boolean;
      sort?: "newest" | "price_asc" | "price_desc";
      offset?: number;
      limit?: number;
    },
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams();
    if (opts?.search) q.set("search", opts.search);
    if (opts?.kind) q.set("kind", opts.kind);
    if (opts?.rarity) q.set("rarity", opts.rarity);
    if (opts?.minPrice !== undefined) q.set("minPrice", String(opts.minPrice));
    if (opts?.maxPrice !== undefined) q.set("maxPrice", String(opts.maxPrice));
    if (opts?.owned !== undefined) q.set("owned", String(opts.owned));
    if (opts?.sort) q.set("sort", opts.sort);
    if (opts?.offset !== undefined) q.set("offset", String(opts.offset));
    if (opts?.limit !== undefined) q.set("limit", String(opts.limit));
    const qs = q.toString();
    return this.request(
      `/v1/market/search${qs ? `?${qs}` : ""}`,
      bearer,
      marketSearchPageSchema,
      undefined,
      signal,
    );
  }

  tradeSessions(
    bearer: string,
    opts?: { state?: "active" | "completed" | "canceled"; limit?: number },
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams();
    if (opts?.state) q.set("state", opts.state);
    if (opts?.limit !== undefined) q.set("limit", String(opts.limit));
    const qs = q.toString();
    return this.request(
      `/v1/trades/sessions${qs ? `?${qs}` : ""}`,
      bearer,
      tradeSessionListSchema,
      undefined,
      signal,
    );
  }

  createTradeSession(
    bearer: string,
    counterpartyId: string,
    requestId?: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/trades/sessions",
      bearer,
      tradeSessionEnvelopeSchema,
      { counterpartyId, ...(requestId ? { requestId } : {}) },
      signal,
    );
  }

  tradeSessionDetail(bearer: string, sessionId: string, signal?: AbortSignal) {
    return this.request(
      `/v1/trades/sessions/${encodeURIComponent(sessionId)}`,
      bearer,
      tradeSessionEnvelopeSchema,
      undefined,
      signal,
    );
  }

  updateTradeSessionOffer(
    bearer: string,
    sessionId: string,
    input: {
      expectedRevision: number;
      coins: number;
      items: Array<{ assetId: string; quantity: number }>;
    },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/trades/sessions/${encodeURIComponent(sessionId)}/offer`,
      bearer,
      tradeSessionEnvelopeSchema,
      input,
      signal,
      "PATCH",
    );
  }

  setTradeSessionReady(
    bearer: string,
    sessionId: string,
    expectedRevision: number,
    ready: boolean,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/trades/sessions/${encodeURIComponent(sessionId)}/ready`,
      bearer,
      tradeSessionEnvelopeSchema,
      { expectedRevision, ready },
      signal,
    );
  }

  confirmTradeSession(
    bearer: string,
    sessionId: string,
    expectedRevision: number,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/trades/sessions/${encodeURIComponent(sessionId)}/confirm`,
      bearer,
      tradeSessionEnvelopeSchema,
      { expectedRevision },
      signal,
    );
  }

  cancelTradeSession(bearer: string, sessionId: string, signal?: AbortSignal) {
    return this.request(
      `/v1/trades/sessions/${encodeURIComponent(sessionId)}/cancel`,
      bearer,
      tradeSessionEnvelopeSchema,
      {},
      signal,
    );
  }

  predictionsSearch(
    bearer: string,
    opts?: {
      search?: string;
      state?: string;
      sort?: "closing_soon" | "newest" | "resolved_recent";
      offset?: number;
      limit?: number;
    },
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams();
    if (opts?.search) q.set("search", opts.search);
    if (opts?.state) q.set("state", opts.state);
    if (opts?.sort) q.set("sort", opts.sort);
    if (opts?.offset !== undefined) q.set("offset", String(opts.offset));
    if (opts?.limit !== undefined) q.set("limit", String(opts.limit));
    const qs = q.toString();
    return this.request(
      `/v1/predictions/markets/search${qs ? `?${qs}` : ""}`,
      bearer,
      predictionSearchPageSchema,
      undefined,
      signal,
    );
  }

  predictionBet(
    bearer: string,
    marketId: string,
    input: {
      requestId: string;
      side: "yes" | "no";
      limitCostCoins: number;
      quantity: number;
    },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/predictions/markets/${encodeURIComponent(marketId)}/bet`,
      bearer,
      z.record(z.string(), z.unknown()),
      input,
      signal,
    );
  }

  // -------------------------------------------------------------------------
  // Lobby, invitations, live limited draft, notifications & DM attachments
  // -------------------------------------------------------------------------
  rooms(
    bearer: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/rooms?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  roomGame(bearer: string, roomId: string, signal?: AbortSignal) {
    return this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}/game`,
      bearer,
      roomGameHandoffSchema,
      undefined,
      signal,
    );
  }

  roomEnrichedDetail(bearer: string, roomId: string, signal?: AbortSignal) {
    return this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}/detail`,
      bearer,
      roomEnrichedDetailSchema,
      undefined,
      signal,
    );
  }

  updateRoomOptions(
    bearer: string,
    roomId: string,
    options: {
      formatId?: string | null;
      aiDifficulty?: "casual" | "standard" | "competitive";
      planechaseEnabled?: boolean;
      rangeOfInfluence?: number;
      allowCustomCards?: boolean;
      shareHostDecks?: boolean;
    },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}/options`,
      bearer,
      roomEnrichedDetailSchema,
      options,
      signal,
      "PATCH",
    );
  }

  /** Issues one invitation to the room. Its token is the capability: never log it. */
  issueRoomInvitation(
    bearer: string,
    roomId: string,
    input: z.input<typeof issueInvitationSchema>,
    signal?: AbortSignal,
  ) {
    const parsed = issueInvitationSchema.safeParse(input);
    return parsed.success
      ? this.request(
          `/v1/rooms/${encodeURIComponent(roomId)}/invitations`,
          bearer,
          issuedInvitationSchema,
          parsed.data,
          signal,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof issuedInvitationSchema>>>({
          status: "fail",
          data: { command: "invalid" },
        });
  }

  inviteRoomByUsername(
    bearer: string,
    roomId: string,
    username: string,
    requestId?: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}/invitations/by-username`,
      bearer,
      roomInviteNotificationAckSchema,
      { username, ...(requestId ? { requestId } : {}) },
      signal,
    );
  }

  /**
   * Takes a seat in a room. A private room admits only the bearer of one of
   * its invitations; the token is required and null where there is none.
   */
  joinRoom(
    bearer: string,
    roomId: string,
    input: z.input<typeof joinRoomSchema>,
    signal?: AbortSignal,
  ) {
    const parsed = joinRoomSchema.safeParse(input);
    return parsed.success
      ? this.request(
          `/v1/rooms/${encodeURIComponent(roomId)}/join`,
          bearer,
          joinRoomAckSchema.refine((ack) => ack.resourceId === roomId),
          parsed.data,
          signal,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof joinRoomAckSchema>>>({
          status: "fail",
          data: { command: "invalid" },
        });
  }

  invitations(
    bearer: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/invitations?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  revokeInvitation(
    bearer: string,
    invitationId: string,
    input: { requestId: string },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/invitations/${encodeURIComponent(invitationId)}/revoke`,
      bearer,
      commandAckSchema,
      input,
      signal,
    );
  }

  limitedDraft(bearer: string, roomId: string, signal?: AbortSignal) {
    return this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}/draft`,
      bearer,
      limitedDraftStateSchema,
      undefined,
      signal,
    );
  }

  startLimitedDraft(
    bearer: string,
    roomId: string,
    sourceId: string,
    requestId: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}/draft/start`,
      bearer,
      limitedDraftAckSchema,
      { sourceId, requestId },
      signal,
    );
  }

  pickLimitedDraftCard(
    bearer: string,
    roomId: string,
    input: { draftId: string; step: number; itemId: string; requestId: string },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}/draft/pick`,
      bearer,
      limitedDraftAckSchema,
      input,
      signal,
    );
  }

  sealLimitedDraftPool(bearer: string, roomId: string, signal?: AbortSignal) {
    return this.request(
      `/v1/rooms/${encodeURIComponent(roomId)}/draft/seal`,
      bearer,
      limitedDraftAckSchema,
      {},
      signal,
    );
  }

  notifications(
    bearer: string,
    after?: string | null,
    limit = 50,
    signal?: AbortSignal,
  ) {
    const q = new URLSearchParams({ limit: String(limit) });
    if (after) q.set("after", after);
    return this.request(
      `/v1/notifications?${q}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  markNotificationsRead(
    bearer: string,
    input: { requestId: string; notificationIds: string[] },
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/notifications/read",
      bearer,
      commandAckSchema,
      input,
      signal,
    );
  }

  sendDmAttachment(
    bearer: string,
    conversationId: string,
    input: {
      requestId: string;
      body?: string;
      attachment: {
        kind: "trade_invite" | "game_invite";
        [key: string]: unknown;
      };
    },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/social/conversations/${encodeURIComponent(conversationId)}/attachments`,
      bearer,
      dmAttachmentMessageSchema,
      input,
      signal,
    );
  }

  /** Compile custom card rules against the authoritative Rust oracle compiler and engine lowering. */
  compileCustomCard(
    bearer: string,
    input: CustomCardCompileInput,
    signal?: AbortSignal,
  ) {
    const parsed = customCardCompileInputSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/custom-cards/compile",
          bearer,
          customCardCompileResultSchema,
          parsed.data,
          signal,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof customCardCompileResultSchema>>
        >({
          status: "fail",
          data: { card: "invalid" },
        });
  }

  /** Standardize custom card Oracle phrasing (deterministic pass + Terra iterative compiler-validated loop). */
  standardizeCustomCard(
    bearer: string,
    input: CustomCardCompileInput,
    signal?: AbortSignal,
  ) {
    const parsed = customCardCompileInputSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/custom-cards/standardize",
          bearer,
          standardizeResultSchema,
          parsed.data,
          signal,
          "POST",
          90000,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof standardizeResultSchema>>>({
          status: "fail",
          data: { faces: "invalid" },
        });
  }

  /** Vision OCR fallback for external PNG/WebP/JPEG card images without Spellwake iTXt metadata. */
  importCustomCardVision(
    bearer: string,
    input: VisionImportRequest,
    signal?: AbortSignal,
  ) {
    const parsed = visionImportRequestSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/custom-cards/import-vision",
          bearer,
          visionImportResultSchema,
          parsed.data,
          signal,
          "POST",
          60000,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof visionImportResultSchema>>>({
          status: "fail",
          data: { image: "invalid" },
        });
  }

  /** List the signed-in account's Open Play Custom Card Vault. */
  listCustomCards(
    bearer: string,
    options: {
      after?: string | null;
      limit?: number;
      includeArchived?: boolean;
      search?: string;
    } = {},
    signal?: AbortSignal,
  ) {
    const params = new URLSearchParams();
    params.set("limit", String(options.limit ?? 50));
    if (options.after) params.set("after", options.after);
    if (options.includeArchived) params.set("includeArchived", "true");
    if (options.search && options.search.trim().length > 0) {
      params.set("search", options.search.trim());
    }
    return this.request(
      `/v1/custom-cards?${params}`,
      bearer,
      customCardPageSchema,
      undefined,
      signal,
    );
  }

  /** Create a new custom card (revision 1) in the account's vault. */
  createCustomCard(
    bearer: string,
    input: SaveCustomCardRequest,
    signal?: AbortSignal,
  ) {
    const parsed = saveCustomCardRequestSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/custom-cards",
          bearer,
          savedCustomCardResponseSchema,
          parsed.data,
          signal,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof savedCustomCardResponseSchema>>
        >({
          status: "fail",
          data: { card: "invalid" },
        });
  }

  /** Save a new immutable revision of an existing custom card. */
  saveCustomCardRevision(
    bearer: string,
    cardId: string,
    input: SaveCustomCardRequest,
    signal?: AbortSignal,
  ) {
    const parsed = saveCustomCardRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(cardId).success
      ? this.request(
          `/v1/custom-cards/${encodeURIComponent(cardId)}/revisions`,
          bearer,
          savedCustomCardResponseSchema,
          parsed.data,
          signal,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof savedCustomCardResponseSchema>>
        >({
          status: "fail",
          data: { card: "invalid" },
        });
  }

  /** Archive or restore a custom card in the owner's vault. */
  archiveCustomCard(
    bearer: string,
    cardId: string,
    input: CustomCardArchiveRequest,
    signal?: AbortSignal,
  ) {
    const parsed = customCardArchiveRequestSchema.safeParse(input);
    return parsed.success && identifierSchema.safeParse(cardId).success
      ? this.request(
          `/v1/custom-cards/${encodeURIComponent(cardId)}`,
          bearer,
          customCardMutationAckSchema,
          parsed.data,
          signal,
          "PATCH",
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof customCardMutationAckSchema>>
        >({
          status: "fail",
          data: { card: "invalid" },
        });
  }

  /** Delete an unreferenced custom card (or archive it automatically if referenced by decks/matches). */
  deleteCustomCard(
    bearer: string,
    cardId: string,
    requestId?: string,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(cardId).success ||
      (requestId !== undefined &&
        !identifierSchema.safeParse(requestId).success)
    ) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof customCardMutationAckSchema>>
      >({
        status: "fail",
        data: { card: "invalid" },
      });
    }
    const qs = requestId ? `?requestId=${encodeURIComponent(requestId)}` : "";
    return this.request(
      `/v1/custom-cards/${encodeURIComponent(cardId)}${qs}`,
      bearer,
      customCardMutationAckSchema,
      undefined,
      signal,
      "DELETE",
    );
  }

  /** Read metadata for a custom card revealed to the caller's seat inside an Open Play match. */
  readRevealedMatchCustomCard(
    bearer: string,
    gameId: string,
    revisionId: string,
    contextId: string,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(gameId).success ||
      !identifierSchema.safeParse(revisionId).success ||
      !identifierSchema.safeParse(contextId).success
    ) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof customCardRevisionViewSchema>>
      >({
        status: "fail",
        data: { card: "invalid" },
      });
    }
    return this.request(
      `/v1/games/${encodeURIComponent(gameId)}/custom-cards/${encodeURIComponent(revisionId)}?contextId=${encodeURIComponent(contextId)}`,
      bearer,
      customCardRevisionViewSchema,
      undefined,
      signal,
    );
  }

  /** Patron-only 1v1 60-card Open Play Quick Test vs. Normal Bot. */
  quickTestCustomCard(
    bearer: string,
    input: QuickTestCommand,
    signal?: AbortSignal,
  ) {
    const parsed = quickTestCommandSchema.safeParse(input);
    return parsed.success
      ? this.request(
          "/v1/open-play/quick-test",
          bearer,
          quickTestAckSchema,
          parsed.data,
          signal,
        )
      : Promise.resolve<ApiResponse<z.infer<typeof quickTestAckSchema>>>({
          status: "fail",
          data: { request: "invalid" },
        });
  }

  /** Read server-published sealed product catalog rows, optionally filtered by set or line. */
  sealedProductCatalog(
    bearer: string,
    query?: { setCode?: string; productLine?: string },
    signal?: AbortSignal,
  ) {
    const params = new URLSearchParams();
    if (query?.setCode) params.set("setCode", query.setCode);
    if (query?.productLine) params.set("productLine", query.productLine);
    const qs = params.size > 0 ? `?${params}` : "";
    return this.request(
      `/v1/sealed/catalog${qs}`,
      bearer,
      sealedProductCatalogResponseSchema,
      undefined,
      signal,
    );
  }

  /** Read active per-set Supply pools with all sealed products, pool quantities, and live quotes. */
  supplyShop(bearer: string, setCode?: string, signal?: AbortSignal) {
    const qs = setCode ? `?setCode=${encodeURIComponent(setCode)}` : "";
    return this.request(
      `/v1/supply/shop${qs}`,
      bearer,
      z.object({
        pools: z.array(
          z.object({
            poolId: z.string(),
            setCode: z.string(),
            setName: z.string().nullable().optional(),
            keyArtUrl: z.string().nullable().optional(),
            origin: z.string(),
            startingPackUnits: z.number(),
            remainingPackUnits: z.number(),
            unlockedPackUnits: z.number(),
            relativeSupplyRatioBps: z.number(),
            products: z.array(
              z.object({
                id: z.string(),
                skuKey: z.string(),
                title: z.string(),
                productLine: z.string(),
                physicalModelKind: z.string(),
                msrpUsdCents: z.number(),
                basePriceCoins: z.string(),
                packEquivalentUnits: z.number(),
                availableQuantity: z.number(),
                unitQuoteCoins: z.string().nullable(),
              }),
            ),
          }),
        ),
      }),
      undefined,
      signal,
    );
  }

  /** Quote an exact coin total for purchasing `quantity` of a sealed product from a set supply pool. */
  supplyShopQuote(
    bearer: string,
    poolId: string,
    sealedProductId: string,
    quantity: number,
    signal?: AbortSignal,
  ) {
    const qs = new URLSearchParams({
      poolId,
      sealedProductId,
      quantity: String(quantity),
    });
    return this.request(
      `/v1/supply/shop/quote?${qs}`,
      bearer,
      z.object({
        quote: z.object({
          poolId: z.string(),
          sealedProductId: z.string(),
          quantity: z.string(),
          remaining: z.string(),
          availableNow: z.string().optional(),
          total: z.string().nullable(),
          policyId: z.string(),
          revision: z.string(),
        }),
      }),
      undefined,
      signal,
    );
  }

  sealedPurchaseReceipt(
    bearer: string,
    body: Parameters<ApplicationApi["buySealedProduct"]>[1],
  ) {
    const rejected = z.strictObject({
      status: z.literal("fail"),
      data: z.record(z.string(), z.string()),
    });
    return this.request(
      "/v1/supply/shop/buy/disposition",
      bearer,
      z.discriminatedUnion("state", [
        z.object({
          state: z.literal("accepted"),
          response: z.object({
            status: z.literal("success"),
            data: z.object({ operationId: identifierSchema }),
          }),
        }),
        z.object({ state: z.literal("rejected"), response: rejected }),
        z.object({ state: z.enum(["unknown", "pending"]), response: z.null() }),
      ]),
      body,
    );
  }

  /** Purchase a sealed product directly from an active shared set supply pool. */
  buySealedProduct(
    bearer: string,
    body: {
      requestId: string;
      poolId: string;
      sealedProductId: string;
      quantity: number;
      maxTotalCoins: string;
    },
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/supply/shop/buy",
      bearer,
      z.object({
        operationId: z.string(),
        poolId: z.string().optional(),
        sealedProductId: z.string().optional(),
        assetDefinitionId: z.string().optional(),
        skuKey: z.string().optional(),
        quantity: z.coerce.number(),
        totalCoins: z.string(),
        unitsDeducted: z.coerce.number().optional(),
        remainingPackUnits: z.coerce.number(),
      }),
      body,
      signal,
    );
  }

  /** Read spoiler-free Commander Bracket badge for a deck revision. */
  deckBracketBadge(bearer: string, revisionId: string, signal?: AbortSignal) {
    if (!identifierSchema.safeParse(revisionId).success) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof deckBracketBadgeSchema>>
      >({ status: "fail", data: { revision: "invalid" } });
    }
    return this.request(
      `/v1/decks/revisions/${encodeURIComponent(revisionId)}/bracket`,
      bearer,
      deckBracketBadgeSchema,
      undefined,
      signal,
    );
  }

  /** Read pre-game SHA-256 entropy commitment for a match participant. */
  gameEntropyCommitment(bearer: string, gameId: string, signal?: AbortSignal) {
    if (!identifierSchema.safeParse(gameId).success) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof gameEntropyCommitmentSchema>>
      >({ status: "fail", data: { game: "invalid" } });
    }
    return this.request(
      `/v1/games/${encodeURIComponent(gameId)}/entropy/commitment`,
      bearer,
      gameEntropyCommitmentSchema,
      undefined,
      signal,
    );
  }

  /** Reveal post-match master seed and Game 1 opening d20 rounds for fair-game verification. */
  gameEntropyReveal(bearer: string, gameId: string, signal?: AbortSignal) {
    if (!identifierSchema.safeParse(gameId).success) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof matchEntropyRevealSchema>>
      >({ status: "fail", data: { game: "invalid" } });
    }
    return this.request(
      `/v1/games/${encodeURIComponent(gameId)}/entropy/reveal`,
      bearer,
      matchEntropyRevealSchema,
      undefined,
      signal,
    );
  }

  /** Read upcoming scheduled Collection Play events (Limited & Swiss). */
  collectionEventCalendar(
    bearer: string,
    query?: { from?: string; until?: string },
    signal?: AbortSignal,
  ) {
    const params = new URLSearchParams();
    if (query?.from) params.set("from", query.from);
    if (query?.until) params.set("until", query.until);
    const qs = params.size > 0 ? `?${params}` : "";
    return this.request(
      `/v1/events/calendar${qs}`,
      bearer,
      collectionEventCalendarResponseSchema,
      undefined,
      signal,
    );
  }

  /** Read anonymized Limited pod roster for a scheduled Limited event. */
  limitedPodRoster(bearer: string, eventId: string, signal?: AbortSignal) {
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof limitedPodRosterSchema>>
      >({ status: "fail", data: { event: "invalid" } });
    }
    return this.request(
      `/v1/events/limited/${encodeURIComponent(eventId)}/roster`,
      bearer,
      limitedPodRosterSchema,
      undefined,
      signal,
    );
  }

  /** Enroll the signed-in account in a Limited pod event. */
  enrollLimitedEvent(
    bearer: string,
    eventId: string,
    requestId: string,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(eventId).success ||
      !identifierSchema.safeParse(requestId).success
    ) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof limitedEnrollAckSchema>>
      >({ status: "fail", data: { request: "invalid" } });
    }
    return this.request(
      `/v1/events/limited/${encodeURIComponent(eventId)}/enroll`,
      bearer,
      limitedEnrollAckSchema,
      { requestId },
      signal,
    );
  }

  /** Register an owned format-matching deck revision in a Swiss tournament. */
  registerSwissTournament(
    bearer: string,
    tournamentId: string,
    input: { deckRevisionId: string; requestId: string },
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(tournamentId).success ||
      !identifierSchema.safeParse(input.deckRevisionId).success ||
      !identifierSchema.safeParse(input.requestId).success
    ) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof eventResourceAckSchema>>
      >({ status: "fail", data: { request: "invalid" } });
    }
    return this.request(
      `/v1/events/swiss/${encodeURIComponent(tournamentId)}/register`,
      bearer,
      eventResourceAckSchema,
      input,
      signal,
    );
  }

  /** Release a pre-start Limited or Swiss event entry hold. */
  cancelEventEntryHold(
    bearer: string,
    input: {
      kind: "limited_enrollment" | "swiss_registration";
      targetId: string;
      requestId: string;
    },
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(input.targetId).success ||
      !identifierSchema.safeParse(input.requestId).success
    ) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof eventResourceAckSchema>>
      >({ status: "fail", data: { request: "invalid" } });
    }
    return this.request(
      "/v1/events/holds/cancel",
      bearer,
      eventResourceAckSchema,
      input,
      signal,
    );
  }

  /** Read authoritative anti-snipe delayed spectator window for a match. */
  spectatorStreamWindow(bearer: string, matchId: string, signal?: AbortSignal) {
    if (!identifierSchema.safeParse(matchId).success) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof spectatorStreamWindowSchema>>
      >({ status: "fail", data: { match: "invalid" } });
    }
    return this.request(
      `/v1/matches/${encodeURIComponent(matchId)}/spectator-window`,
      bearer,
      spectatorStreamWindowSchema,
      undefined,
      signal,
    );
  }

  /** Read earned Limited and Swiss event trophies for a player account. */
  accountTrophies(bearer: string, playerId: string, signal?: AbortSignal) {
    if (!identifierSchema.safeParse(playerId).success) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof accountTrophiesResponseSchema>>
      >({ status: "fail", data: { player: "invalid" } });
    }
    return this.request(
      `/v1/players/${encodeURIComponent(playerId)}/trophies`,
      bearer,
      accountTrophiesResponseSchema,
      undefined,
      signal,
    );
  }

  /** Purchase a partial lot from a multi-copy marketplace listing. */
  buyListingPartial(
    bearer: string,
    listingId: string,
    input: BuyListingPartialRequest,
    signal?: AbortSignal,
  ) {
    const parsed = buyListingPartialRequestSchema.safeParse(input);
    if (!identifierSchema.safeParse(listingId).success || !parsed.success) {
      return Promise.resolve<ApiResponse<z.infer<typeof marketFillAckSchema>>>({
        status: "fail",
        data: { order: "invalid" },
      });
    }
    return this.request(
      `/v1/market/listings/${encodeURIComponent(listingId)}/buy-partial`,
      bearer,
      marketFillAckSchema,
      parsed.data,
      signal,
    );
  }

  /** Read open marketplace buy orders (public + caller ownership flag). */
  listBuyOrders(bearer: string, signal?: AbortSignal) {
    const buyOrderAssetSchema = z.discriminatedUnion("kind", [
      z.object({ kind: z.literal("card"), printingId: z.string() }),
      z.object({ kind: z.literal("pack"), recipeId: z.string() }),
      z.object({ kind: z.literal("coin"), currencyKey: z.string() }),
    ]);
    const buyOrderListSchema = z.object({
      items: z.array(
        z.object({
          id: z.string(),
          assetId: z.string(),
          asset: buyOrderAssetSchema,
          quantity: z.string(),
          remainingQuantity: z.string(),
          unitPriceCoins: z.string(),
          state: z.string(),
          revision: z.string(),
          isMine: z.boolean(),
          createdAt: z.string().nullable().optional(),
        }),
      ),
    });
    return this.request(
      "/v1/market/buy-orders",
      bearer,
      buyOrderListSchema,
      undefined,
      signal,
    );
  }

  /** Place a coin-escrowed marketplace buy order for a card or pack asset. */
  placeBuyOrder(
    bearer: string,
    input: PlaceBuyOrderRequest,
    signal?: AbortSignal,
  ) {
    const parsed = placeBuyOrderRequestSchema.safeParse(input);
    if (!parsed.success) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof marketBuyOrderAckSchema>>
      >({ status: "fail", data: { order: "invalid" } });
    }
    return this.request(
      "/v1/market/buy-orders",
      bearer,
      marketBuyOrderAckSchema,
      parsed.data,
      signal,
    );
  }

  /** Cancel an open marketplace buy order and release its escrowed coins. */
  cancelBuyOrder(
    bearer: string,
    orderId: string,
    requestId: string,
    signal?: AbortSignal,
  ) {
    if (
      !identifierSchema.safeParse(orderId).success ||
      !identifierSchema.safeParse(requestId).success
    ) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof marketBuyOrderAckSchema>>
      >({ status: "fail", data: { order: "invalid" } });
    }
    return this.request(
      `/v1/market/buy-orders/${encodeURIComponent(orderId)}/cancel`,
      bearer,
      marketBuyOrderAckSchema,
      { requestId },
      signal,
    );
  }

  /** Fill all or part of another player's open marketplace buy order. */
  fillBuyOrder(
    bearer: string,
    orderId: string,
    input: FillBuyOrderRequest,
    signal?: AbortSignal,
  ) {
    const parsed = fillBuyOrderRequestSchema.safeParse(input);
    if (!identifierSchema.safeParse(orderId).success || !parsed.success) {
      return Promise.resolve<ApiResponse<z.infer<typeof marketFillAckSchema>>>({
        status: "fail",
        data: { order: "invalid" },
      });
    }
    return this.request(
      `/v1/market/buy-orders/${encodeURIComponent(orderId)}/fill`,
      bearer,
      marketFillAckSchema,
      parsed.data,
      signal,
    );
  }

  // -------------------------------------------------------------------------
  // First-Class Cubes
  // -------------------------------------------------------------------------

  /** List the authenticated user's cubes, optionally filtered by play mode. */
  listCubes(bearer: string, mode?: CubeMode, signal?: AbortSignal) {
    if (mode !== undefined && !cubeModeSchema.safeParse(mode).success) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof cubeListResponseSchema>>
      >({ status: "fail", data: { mode: "invalid" } });
    }
    const qs = mode ? `?mode=${encodeURIComponent(mode)}` : "";
    return this.request(
      `/v1/cubes${qs}`,
      bearer,
      cubeListResponseSchema,
      undefined,
      signal,
    );
  }

  /** Create a new Open Play or Collection Play Cube. */
  createCube(
    bearer: string,
    input: {
      mode: CubeMode;
      name: string;
      description?: string | null;
      isCommanderCube?: boolean;
    },
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      cubeId: identifierSchema,
      revisionId: identifierSchema,
    });
    return this.request("/v1/cubes", bearer, ackSchema, input, signal);
  }

  /** Read one owned Cube together with its current revision, entries, and custom entries. */
  readCubeDetail(bearer: string, cubeId: string, signal?: AbortSignal) {
    const detailSchema = z.strictObject({
      cube: z.record(z.string(), z.unknown()),
      revision: z.record(z.string(), z.unknown()).nullable(),
      entries: z.array(z.record(z.string(), z.unknown())),
      customEntries: z.array(z.record(z.string(), z.unknown())),
    });
    if (!identifierSchema.safeParse(cubeId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof detailSchema>>>({
        status: "fail",
        data: { cube: "invalid" },
      });
    }
    return this.request(
      `/v1/cubes/${encodeURIComponent(cubeId)}`,
      bearer,
      detailSchema,
      undefined,
      signal,
    );
  }

  /** Seal a new immutable Cube revision with entries, rules, appearance, and showcase card. */
  async saveCubeRevision(
    bearer: string,
    cubeId: string,
    input: {
      entries: CubeEntryInput[];
      customEntries?: CubeCustomEntryInput[];
      rules?: CubeRules;
      faceDefinitionId?: string | null;
      facePrintingId?: string | null;
      faceCustomCardRevisionId?: string | null;
      name?: string;
      description?: string | null;
      appearance?: AppearanceSelection | null;
    },
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      cubeId: identifierSchema,
      revisionId: identifierSchema,
      revisionNumber: z.number().int().positive(),
      cardCount: z.number().int().nonnegative(),
      hasCustomCards: z.boolean(),
      playable: z.boolean(),
    });
    const entriesParsed = z
      .array(cubeEntryInputSchema)
      .safeParse(input.entries);
    const customParsed =
      input.customEntries === undefined
        ? { success: true as const }
        : z.array(cubeCustomEntryInputSchema).safeParse(input.customEntries);
    const rulesParsed =
      input.rules === undefined
        ? { success: true as const }
        : cubeRulesSchema.safeParse(input.rules);
    const appearanceParsed =
      input.appearance === undefined || input.appearance === null
        ? { success: true as const }
        : appearanceSchema.safeParse(input.appearance);
    if (
      !identifierSchema.safeParse(cubeId).success ||
      !entriesParsed.success ||
      !customParsed.success ||
      !rulesParsed.success ||
      !appearanceParsed.success
    ) {
      const reason = !rulesParsed.success
        ? (rulesParsed.error.issues[0]?.message ?? "invalid rules")
        : !entriesParsed.success
          ? (entriesParsed.error.issues[0]?.message ?? "invalid entries")
          : "invalid";
      return {
        status: "fail",
        data: { cube: reason },
      } as ApiResponse<z.infer<typeof ackSchema>>;
    }
    const result = await this.request(
      `/v1/cubes/${encodeURIComponent(cubeId)}/revisions`,
      bearer,
      ackSchema,
      input,
      signal,
    );
    if (
      result.status === "fail" &&
      result.data.body === "invalid" &&
      (input.facePrintingId !== undefined || input.appearance !== undefined)
    ) {
      const legacyInput = { ...input };
      delete legacyInput.facePrintingId;
      delete legacyInput.appearance;
      return this.request(
        `/v1/cubes/${encodeURIComponent(cubeId)}/revisions`,
        bearer,
        ackSchema,
        legacyInput,
        signal,
      );
    }
    return result;
  }

  /** Duplicate an owned Cube together with its current sealed revision and appearance. */
  duplicateCube(
    bearer: string,
    cubeId: string,
    input?: { name?: string },
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      cubeId: identifierSchema,
      revisionId: identifierSchema,
    });
    if (!identifierSchema.safeParse(cubeId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { cube: "invalid" },
      });
    }
    return this.request(
      `/v1/cubes/${encodeURIComponent(cubeId)}/duplicate`,
      bearer,
      ackSchema,
      input ?? {},
      signal,
    );
  }

  /** Soft-archive an owned Cube. */
  archiveCube(bearer: string, cubeId: string, signal?: AbortSignal) {
    const ackSchema = z.strictObject({ cubeId: identifierSchema });
    if (!identifierSchema.safeParse(cubeId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { cube: "invalid" },
      });
    }
    return this.request(
      `/v1/cubes/${encodeURIComponent(cubeId)}`,
      bearer,
      ackSchema,
      undefined,
      signal,
      "DELETE",
    );
  }

  /** Fetches a public Cube Cobra link and normalizes it to Spellwake cube list text. */
  resolveCubeLink(bearer: string, url: string) {
    const parsed = resolveCubeLinkRequestSchema.safeParse({ url });
    return parsed.success
      ? this.request(
          "/v1/cubes/import/link",
          bearer,
          resolveCubeLinkResponseSchema,
          parsed.data,
        )
      : Promise.resolve<
          ApiResponse<z.infer<typeof resolveCubeLinkResponseSchema>>
        >({ status: "fail", data: { url: "unsupported" } });
  }

  /** Parse a CubeCobra plain-text or CSV payload and optionally validate pack collation. */
  importCubeCobra(
    bearer: string,
    input: { text: string; validateRules?: CubeRules; seatCount?: number },
    signal?: AbortSignal,
  ) {
    const resSchema = z.strictObject({
      entries: z.array(
        z.strictObject({
          cardId: z.string(),
          name: z.string(),
          quantity: z.number().int().min(1),
          tags: z.array(z.string()),
        }),
      ),
      totalCards: z.number().int().nonnegative(),
      playable: z.boolean(),
      validationError: z.string().nullable(),
    });
    return this.request(
      "/v1/cubes/import-cubecobra",
      bearer,
      resSchema,
      input,
      signal,
    );
  }

  /** Export Cube entries into clean CubeCobra plain-text format. */
  exportCubeCobra(
    bearer: string,
    entries: Array<{
      cardId: string;
      name: string;
      quantity: number;
      tags: string[];
    }>,
    signal?: AbortSignal,
  ) {
    const resSchema = z.strictObject({ text: z.string() });
    return this.request(
      "/v1/cubes/export-cubecobra",
      bearer,
      resSchema,
      { entries },
      signal,
    );
  }

  /** Read custom cards inside a sealed Open Play Cube revision (owner or seated event drafter). */
  readCubeRevisionCustomCards(
    bearer: string,
    revisionId: string,
    eventId?: string,
    signal?: AbortSignal,
  ) {
    const resSchema = z.strictObject({
      customCards: z.array(z.record(z.string(), z.unknown())),
    });
    if (!identifierSchema.safeParse(revisionId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof resSchema>>>({
        status: "fail",
        data: { revision: "invalid" },
      });
    }
    const qs = eventId ? `?eventId=${encodeURIComponent(eventId)}` : "";
    return this.request(
      `/v1/cubes/revisions/${encodeURIComponent(revisionId)}/custom-cards${qs}`,
      bearer,
      resSchema,
      undefined,
      signal,
    );
  }

  // -------------------------------------------------------------------------
  // Unified Events & Lobby
  // -------------------------------------------------------------------------

  /** List visible public/joinable lobbies and scheduled events. */
  listEvents(
    bearer: string,
    filter?: { playMode?: EventPlayMode; state?: EventState; limit?: number },
    signal?: AbortSignal,
  ) {
    const listSchema = z.strictObject({
      events: z.array(z.record(z.string(), z.unknown())),
    });
    const params = new URLSearchParams();
    if (filter?.playMode) params.set("playMode", filter.playMode);
    if (filter?.state) params.set("state", filter.state);
    if (filter?.limit) params.set("limit", String(filter.limit));
    const qs = params.toString();
    return this.request(
      `/v1/events${qs ? `?${qs}` : ""}`,
      bearer,
      listSchema,
      undefined,
      signal,
    );
  }

  /** Create a new unified player-hosted event lobby. */
  createEventLobby(
    bearer: string,
    params: Record<string, unknown>,
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      eventId: identifierSchema,
      hostParticipantId: identifierSchema.nullable().optional(),
      inviteCode: z.string().nullable().optional(),
      lobbyExpiresAt: z.string().nullable().optional(),
    });
    return this.request("/v1/events", bearer, ackSchema, params, signal);
  }

  submitPhantomAction(
    bearer: string,
    eventId: string,
    itemIds: string[],
    basics?: Record<string, number>,
  ) {
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/phantom`,
      bearer,
      z.union([
        z.object({ pickedCount: z.number() }),
        z.object({ deckRevisionId: identifierSchema }),
      ]),
      { itemIds, basics },
    );
  }

  submitTournamentDeck(bearer: string, eventId: string, input: {
    round: number;
    revisionId: string;
    main: string[];
    basics: Record<string, number>;
    sideBasics: Record<string, number>;
  }) {
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/between-rounds`,
      bearer,
      z.object({ deckRevisionId: identifierSchema }),
      input,
    );
  }

  /** Read one unified event with participants, prize slots, lent decks, and chat messages. */
  readEventDetail(bearer: string, eventId: string, signal?: AbortSignal) {
    const detailSchema = z.strictObject({
      event: eventSummarySchema.or(z.record(z.string(), z.unknown())),
      participants: z.array(
        eventParticipantSchema.or(z.record(z.string(), z.unknown())),
      ),
      prizeSlots: z.array(
        eventPrizeSlotSchema.or(z.record(z.string(), z.unknown())),
      ),
      lentDecks: z
        .array(z.record(z.string(), z.unknown()))
        .optional()
        .default([]),
      messages: z
        .array(z.record(z.string(), z.unknown()))
        .optional()
        .default([]),
      pairings: z
        .array(z.record(z.string(), z.unknown()))
        .optional()
        .default([]),
      podSeats: z
        .array(z.record(z.string(), z.unknown()))
        .optional()
        .default([]),
      myDeck: z
        .array(z.record(z.string(), z.unknown()))
        .optional()
        .default([]),
    });
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof detailSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}`,
      bearer,
      detailSchema,
      undefined,
      signal,
    );
  }

  /** Sync and read the caller's active League Milestones and today's 3 daily offers. */
  leagueMilestones(bearer: string, signal?: AbortSignal) {
    return this.request(
      "/v1/league/milestones",
      bearer,
      leagueMilestonesPayloadSchema,
      undefined,
      signal,
    );
  }

  /** Start one of today's server-rolled daily League Milestone offers (atomic coin buy-in). */
  startMilestone(
    bearer: string,
    input: { offerId: string; requestId: string },
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/league/milestones/start",
      bearer,
      startMilestoneResponseSchema,
      input,
      signal,
    );
  }

  /** Abandon an active League Milestone while preserving already-earned step rewards. */
  abandonMilestone(
    bearer: string,
    milestoneId: string,
    input: { requestId: string },
    signal?: AbortSignal,
  ) {
    if (!identifierSchema.safeParse(milestoneId).success) {
      return Promise.resolve<
        ApiResponse<z.infer<typeof abandonMilestoneResponseSchema>>
      >({
        status: "fail",
        data: { milestone: "invalid" },
      });
    }
    return this.request(
      `/v1/league/milestones/${encodeURIComponent(milestoneId)}/abandon`,
      bearer,
      abandonMilestoneResponseSchema,
      input,
      signal,
    );
  }

  /** Submit a player bug report with diagnostics and optional image attachments. */
  submitBugReport(
    bearer: string,
    input: {
      category: "visual" | "gameplay" | "cards" | "market" | "other";
      description: string;
      route?: string | null;
      diagnostics: unknown;
      attachments: readonly {
        name: string;
        mimeType: string;
        dataUrl: string;
        autoCaptured?: boolean;
      }[];
    },
    signal?: AbortSignal,
  ) {
    return this.request(
      "/v1/bug-reports",
      bearer,
      bugReportResponseSchema,
      input,
      signal,
    );
  }

  /** Join a player-hosted event lobby (with optional pack subsidization, team, or invite code). */
  joinEventLobby(
    bearer: string,
    eventId: string,
    input: {
      teamRef?: string | null;
      deckRevisionId?: string | null;
      ownedPacksToUse?: number;
      ownedPackMix?: Record<string, number> | null;
      poolId?: string | null;
      inviteCode?: string | null;
    } = {},
    signal?: AbortSignal,
  ) {
    const ackSchema = z.record(z.string(), z.unknown());
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/join`,
      bearer,
      ackSchema,
      input,
      signal,
    );
  }

  /** Leave a lobby pre-start and release holds. */
  leaveEventLobby(bearer: string, eventId: string, signal?: AbortSignal) {
    const ackSchema = z.record(z.string(), z.unknown());
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/leave`,
      bearer,
      ackSchema,
      {},
      signal,
    );
  }

  /** Host cancels a lobby pre-start and releases all holds. */
  cancelEventLobby(bearer: string, eventId: string, signal?: AbortSignal) {
    const ackSchema = z.record(z.string(), z.unknown());
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/cancel`,
      bearer,
      ackSchema,
      {},
      signal,
    );
  }

  /** Host adds an AI bot seat to a lobby. */
  addEventAiBotSeat(
    bearer: string,
    eventId: string,
    input: {
      seatIndex?: number;
      aiTier?: "normal" | "advanced";
      teamRef?: string | null;
      poolId?: string | null;
    } = {},
    signal?: AbortSignal,
  ) {
    const ackSchema = z.record(z.string(), z.unknown());
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/bots`,
      bearer,
      ackSchema,
      input,
      signal,
    );
  }

  /** Preserve the participant, loans and funding while changing a bot's tier. */
  setEventAiBotTier(
    bearer: string,
    eventId: string,
    participantId: string,
    aiTier: "normal" | "advanced",
    signal?: AbortSignal,
  ) {
    const ack = z.object({
      participantId: identifierSchema,
      aiTier: z.enum(["normal", "advanced"]),
    });
    if (
      !identifierSchema.safeParse(eventId).success ||
      !identifierSchema.safeParse(participantId).success
    ) {
      return Promise.resolve<ApiResponse<z.infer<typeof ack>>>({
        status: "fail",
        data: { participant: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/bots/tier`,
      bearer,
      ack,
      { participantId, aiTier },
      signal,
    );
  }

  /** Host starts a filled event lobby atomically. */
  startEventLobby(bearer: string, eventId: string, signal?: AbortSignal) {
    const ackSchema = z.record(z.string(), z.unknown());
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/start`,
      bearer,
      ackSchema,
      {},
      signal,
      "POST",
      60_000,
    );
  }

  /** Host updates table visibility while in lobby. */
  updateEventVisibility(
    bearer: string,
    eventId: string,
    visibility: "open" | "friends_only" | "invite_only",
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      eventId: identifierSchema,
      visibility: z.enum(["open", "friends_only", "invite_only"]),
    });
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/visibility`,
      bearer,
      ackSchema,
      { visibility },
      signal,
    );
  }

  /** Seated player selects their own or a host-lent deck revision in lobby. */
  selectEventDeck(
    bearer: string,
    eventId: string,
    deckRevisionId: string | null,
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      eventId: identifierSchema,
      deckRevisionId: identifierSchema.nullable(),
    });
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/deck`,
      bearer,
      ackSchema,
      { deckRevisionId },
      signal,
    );
  }

  /** Seated player toggles Ready state (auto-starts 5s countdown when full & all ready). */
  setEventReady(
    bearer: string,
    eventId: string,
    ready: boolean,
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      eventId: identifierSchema,
      isReady: z.boolean(),
      countdownEndsAt: z.string().nullable(),
    });
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/ready`,
      bearer,
      ackSchema,
      { ready },
      signal,
    );
  }

  /** A seated player can stop the countdown and withdraw their readiness. */
  triggerEventCountdown(
    bearer: string,
    eventId: string,
    cancel = false,
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      eventId: identifierSchema,
      countdownEndsAt: z.string().nullable(),
    });
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/countdown`,
      bearer,
      ackSchema,
      { cancel },
      signal,
    );
  }

  /** Host removes a seated player or AI bot and releases holds. */
  kickEventParticipant(
    bearer: string,
    eventId: string,
    participantId: string,
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      eventId: identifierSchema,
      removedParticipantId: identifierSchema,
    });
    if (
      !identifierSchema.safeParse(eventId).success ||
      !identifierSchema.safeParse(participantId).success
    ) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { participant: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/kick`,
      bearer,
      ackSchema,
      { participantId },
      signal,
    );
  }

  designateEventEmperor(
    bearer: string,
    eventId: string,
    participantId: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/emperor`,
      bearer,
      z.strictObject({ eventId: identifierSchema, participantId: identifierSchema }),
      { participantId },
      signal,
    );
  }

  /** Switch a seated participant's team in lobby. */
  switchEventTeam(
    bearer: string,
    eventId: string,
    teamRef: string,
    participantId?: string | null,
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      eventId: identifierSchema,
      participantId: identifierSchema,
      teamRef: z.string(),
    });
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/team`,
      bearer,
      ackSchema,
      { teamRef, ...(participantId ? { participantId } : {}) },
      signal,
    );
  }

  /** Host lends specific Open Play decks to a seated guest. */
  setEventLentDecks(
    bearer: string,
    eventId: string,
    participantId: string,
    deckIds: readonly string[],
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      eventId: identifierSchema,
      participantId: identifierSchema,
      lentCount: z.number().int().nonnegative(),
    });
    if (
      !identifierSchema.safeParse(eventId).success ||
      !identifierSchema.safeParse(participantId).success
    ) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { participant: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/lent-decks`,
      bearer,
      ackSchema,
      { participantId, deckIds },
      signal,
    );
  }

  /** Send a persisted table lobby chat message. */
  sendEventChatMessage(
    bearer: string,
    eventId: string,
    body: string,
    signal?: AbortSignal,
  ) {
    const ackSchema = z.strictObject({
      id: identifierSchema,
      eventId: identifierSchema,
      senderAccountId: identifierSchema.nullable(),
      kind: z.enum(["message", "system"]),
      body: z.string(),
      createdAt: z.string(),
    });
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/messages`,
      bearer,
      ackSchema,
      { body },
      signal,
    );
  }

  /** Drop from a running event. */
  dropFromEvent(bearer: string, eventId: string, signal?: AbortSignal) {
    const ackSchema = z.record(z.string(), z.unknown());
    if (!identifierSchema.safeParse(eventId).success) {
      return Promise.resolve<ApiResponse<z.infer<typeof ackSchema>>>({
        status: "fail",
        data: { event: "invalid" },
      });
    }
    return this.request(
      `/v1/events/${encodeURIComponent(eventId)}/drop`,
      bearer,
      ackSchema,
      {},
      signal,
    );
  }

  /** Read the authenticated account's active match and/or active synchronous event. */
  readMyActiveSession(bearer: string, signal?: AbortSignal) {
    return this.request(
      "/v1/me/active-session",
      bearer,
      activeSessionResponseSchema,
      undefined,
      signal,
    );
  }

  /** Submit a private player report (never routed to public bug reports or GitHub). */
  submitPlayerReport(
    bearer: string,
    payload: {
      reportedAccountId: string;
      sourceSurface:
        | "lobby_seat"
        | "lobby_chat"
        | "game_seat"
        | "table_chat"
        | "direct_message"
        | "profile";
      reason:
        | "harassment"
        | "abusive_language"
        | "threats"
        | "discrimination"
        | "spam"
        | "inappropriate_messages"
        | "preventing_game_start"
        | "repeated_countdown_stop"
        | "lobby_disruption"
        | "other_misconduct";
      explanation?: string | null;
      eventId?: string | null;
      matchId?: string | null;
      conversationId?: string | null;
      messageIds?: readonly string[];
    },
    signal?: AbortSignal,
  ) {
    const receiptSchema = z.strictObject({
      reportId: identifierSchema,
      referenceCode: z.string(),
      deduplicated: z.boolean(),
    });
    return this.request(
      "/v1/reports",
      bearer,
      receiptSchema,
      payload,
      signal,
    );
  }

  /** Read the caller's own submitted player report receipts. */
  readMyPlayerReports(bearer: string, signal?: AbortSignal) {
    const schema = z.object({
      items: z.array(
        z.object({
          id: identifierSchema,
          referenceCode: z.string(),
          sourceSurface: z.string(),
          reason: z.string(),
          status: z.string(),
          createdAt: z.string(),
        }),
      ),
    });
    return this.request("/v1/reports/mine", bearer, schema, undefined, signal);
  }

  /** Read active restrictions, warnings, and appeal statuses on the current account. */
  readMyAccountRestrictions(bearer: string, signal?: AbortSignal) {
    const schema = z.object({
      restrictions: z.array(
        z.object({
          id: identifierSchema,
          scope: z.string(),
          actionKind: z.string(),
          reason: z.string(),
          startsAt: z.string(),
          expiresAt: z.string().nullable(),
          liftedAt: z.string().nullable(),
          isActive: z.boolean(),
          appeal: z
            .object({
              id: identifierSchema,
              status: z.string(),
              createdAt: z.string(),
              reviewedAt: z.string().nullable(),
              reviewNote: z.string().nullable(),
            })
            .nullable(),
        }),
      ),
    });
    return this.request(
      "/v1/account/restrictions",
      bearer,
      schema,
      undefined,
      signal,
    );
  }

  /** Submit an appeal for a restriction on the caller's account. */
  submitRestrictionAppeal(
    bearer: string,
    restrictionId: string,
    explanation: string,
    signal?: AbortSignal,
  ) {
    const schema = z.strictObject({
      appealId: identifierSchema,
      status: z.string(),
    });
    return this.request(
      `/v1/account/restrictions/${encodeURIComponent(restrictionId)}/appeal`,
      bearer,
      schema,
      { explanation },
      signal,
    );
  }

  /** Verify whether the current signed-in account holds an active moderation role. */
  readModeratorMe(bearer: string, signal?: AbortSignal) {
    return this.request(
      "/v1/moderation/me",
      bearer,
      z.strictObject({ isModerator: z.boolean() }),
      undefined,
      signal,
    );
  }

  /** Staff-only: list and filter submitted player reports. */
  moderationListReports(
    bearer: string,
    params?: { status?: string; q?: string },
    signal?: AbortSignal,
  ) {
    const query = new URLSearchParams();
    if (params?.status) query.set("status", params.status);
    if (params?.q) query.set("q", params.q);
    const suffix = query.toString() ? `?${query.toString()}` : "";
    const schema = z.object({
      items: z.array(
        z.object({
          id: identifierSchema,
          referenceCode: z.string(),
          status: z.string(),
          sourceSurface: z.string(),
          reason: z.string(),
          reportedAccountId: identifierSchema,
          reportedUsername: z.string(),
          reporterUsername: z.string(),
          assignedModeratorId: identifierSchema.nullable(),
          assignedUsername: z.string().nullable(),
          eventId: identifierSchema.nullable(),
          matchId: identifierSchema.nullable(),
          createdAt: z.string(),
          updatedAt: z.string(),
        }),
      ),
    });
    return this.request(
      `/v1/moderation/reports${suffix}`,
      bearer,
      schema,
      undefined,
      signal,
    );
  }

  /** Staff-only: read full case detail, server-verified evidence, and lobby disruption timeline. */
  moderationCaseDetail(bearer: string, reportId: string, signal?: AbortSignal) {
    return this.request(
      `/v1/moderation/reports/${encodeURIComponent(reportId)}`,
      bearer,
      z.record(z.string(), z.unknown()),
      undefined,
      signal,
    );
  }

  /** Staff-only: assign a moderation case to self. */
  moderationAssignCase(bearer: string, reportId: string, signal?: AbortSignal) {
    return this.request(
      `/v1/moderation/reports/${encodeURIComponent(reportId)}/assign`,
      bearer,
      z.record(z.string(), z.unknown()),
      {},
      signal,
    );
  }

  /** Staff-only: record an internal note on a moderation case. */
  moderationAddNote(
    bearer: string,
    reportId: string,
    body: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/moderation/reports/${encodeURIComponent(reportId)}/notes`,
      bearer,
      z.record(z.string(), z.unknown()),
      { body },
      signal,
    );
  }

  /** Staff-only: dismiss a report, issue a warning, or apply a scoped temporary ban. */
  moderationResolveCase(
    bearer: string,
    reportId: string,
    payload: {
      outcome: "dismiss" | "warning" | "temporary_ban";
      scope?:
        | "messaging"
        | "matchmaking"
        | "event_participation"
        | "hosting"
        | "full_suspension";
      durationMinutes?: number;
      reason?: string;
      resolutionNote?: string;
    },
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/moderation/reports/${encodeURIComponent(reportId)}/resolve`,
      bearer,
      z.record(z.string(), z.unknown()),
      payload,
      signal,
    );
  }

  /** Staff-only: lift an active restriction early. */
  moderationLiftRestriction(
    bearer: string,
    restrictionId: string,
    reason?: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/moderation/restrictions/${encodeURIComponent(restrictionId)}/lift`,
      bearer,
      z.record(z.string(), z.unknown()),
      reason ? { reason } : {},
      signal,
    );
  }

  /** Staff-only: list restriction appeals. */
  moderationListAppeals(
    bearer: string,
    status?: string,
    signal?: AbortSignal,
  ) {
    const suffix = status ? `?status=${encodeURIComponent(status)}` : "";
    return this.request(
      `/v1/moderation/appeals${suffix}`,
      bearer,
      z.object({ items: z.array(z.record(z.string(), z.unknown())) }),
      undefined,
      signal,
    );
  }

  /** Staff-only: uphold or reverse an appeal. */
  moderationDecideAppeal(
    bearer: string,
    appealId: string,
    decision: "upheld" | "reversed",
    reviewNote?: string,
    signal?: AbortSignal,
  ) {
    return this.request(
      `/v1/moderation/appeals/${encodeURIComponent(appealId)}/decide`,
      bearer,
      z.record(z.string(), z.unknown()),
      { decision, ...(reviewNote ? { reviewNote } : {}) },
      signal,
    );
  }

  /** Staff-only: inspect the tamper-resistant moderation audit log. */
  moderationAuditLog(bearer: string, signal?: AbortSignal) {
    return this.request(
      "/v1/moderation/audit",
      bearer,
      z.object({ items: z.array(z.record(z.string(), z.unknown())) }),
      undefined,
      signal,
    );
  }
}

/** Refinement must stay total even when an earlier nested URL refinement reported an issue. */
function patreonAuthorizationState(value: string, expected: string): boolean {
  try {
    return new URL(value).searchParams.get("state") === expected;
  } catch {
    return false;
  }
}

export const leagueMilestoneStepSchema = z.object({
  index: z.number().int().nonnegative(),
  objective: z.string(),
  factKind: z.string(),
  target: z.number().int().positive(),
  rewardCoins: z.number().int().nonnegative(),
  iconKey: z.string(),
  state: z.enum(["completed", "active", "locked"]),
  current: z.number().int().nonnegative(),
  awardedAt: z.string().nullable().optional(),
});

export const leagueActiveMilestoneSchema = z.object({
  id: z.string(),
  definitionKey: z.string(),
  title: z.string(),
  artQuery: z.string(),
  iconKey: z.string(),
  buyInCoins: z.number().int().nonnegative(),
  status: z.enum(["active", "completed", "abandoned", "expired"]),
  currentStepIndex: z.number().int().nonnegative(),
  currentStepProgress: z.number().int().nonnegative(),
  startedAt: z.string(),
  expiresAt: z.string(),
  steps: z.array(leagueMilestoneStepSchema),
});

export const leagueMilestoneDailyOfferSchema = z.object({
  offerId: z.string(),
  slotIndex: z.number().int().nonnegative(),
  definitionKey: z.string(),
  title: z.string(),
  artQuery: z.string(),
  iconKey: z.string(),
  durationDays: z.number().int().positive(),
  buyInCoins: z.number().int().nonnegative(),
  stepCount: z.number().int().positive(),
  totalRewardCoins: z.number().int().nonnegative(),
  startedToday: z.boolean(),
});

export const leagueMilestoneWeeklyCooldownSchema = z.object({
  onCooldown: z.boolean(),
  bigProfitCount: z.number().int().nonnegative(),
  bigProfitLimit: z.number().int().positive(),
  profitableCount: z.number().int().nonnegative(),
  profitableLimit: z.number().int().positive(),
  resetsAt: z.string(),
});

export const leagueMilestonesPayloadSchema = z.object({
  activeMilestones: z.array(leagueActiveMilestoneSchema),
  dailyOffers: z.array(leagueMilestoneDailyOfferSchema),
  maxActiveSlots: z.number().int().positive(),
  utcDay: z.string(),
  resetsAt: z.string(),
  weeklyCooldown: leagueMilestoneWeeklyCooldownSchema.optional(),
});

export const startMilestoneResponseSchema = z.object({
  assignmentId: z.string(),
  definitionKey: z.string(),
  chargedCoins: z.number().int().nonnegative(),
  remainingAvailableCoins: z.number().int().nonnegative(),
  milestones: leagueMilestonesPayloadSchema,
});

export const abandonMilestoneResponseSchema = z.object({
  abandonedId: z.string(),
  milestones: leagueMilestonesPayloadSchema,
});

export const bugReportResponseSchema = z.object({
  bugReportId: z.string().nullable().optional(),
});

export type LeagueMilestoneStep = z.infer<typeof leagueMilestoneStepSchema>;
export type LeagueActiveMilestone = z.infer<typeof leagueActiveMilestoneSchema>;
export type LeagueMilestoneDailyOffer = z.infer<
  typeof leagueMilestoneDailyOfferSchema
>;
export type LeagueMilestonesPayload = z.infer<
  typeof leagueMilestonesPayloadSchema
>;
export type StartMilestoneResponse = z.infer<
  typeof startMilestoneResponseSchema
>;
export type AbandonMilestoneResponse = z.infer<
  typeof abandonMilestoneResponseSchema
>;
