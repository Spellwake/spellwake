import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactElement,
} from "react";
import { useParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { StageEmpty } from "../../components/StageEmpty";
import {
  friendlyErrorMessage,
  friendlyFailMessage,
} from "../../lib/friendly-errors";
import { CustomCardsGalleryPage } from "./CustomCardsGalleryPage";
import type { CustomCardsStudioSource } from "./custom-cards-types";
import { loadWithRetry } from "../route-preload";

const LazyCustomCardBuilderPage = lazy(
  loadWithRetry(() =>
    import("./CustomCardBuilderPage").then((m) => ({
      default: m.CustomCardBuilderPage,
    })),
  ),
);

function useCustomCardsSource(): CustomCardsStudioSource {
  const { state, services } = useAccount();
  const queries = useQueryClient();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;

  const [bearer, setBearer] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    if (!owner || !services) {
      setBearer(null);
      return;
    }
    void ownerBearer(services, owner)
      .then((tok) => {
        if (alive) setBearer(tok);
      })
      .catch(() => {
        if (alive) setBearer(null);
      });
    return () => {
      alive = false;
    };
  }, [owner, services]);

  const vaultQuery = useQuery({
    queryKey: ["custom-cards-vault", owner?.accountId, owner?.sessionId],
    enabled: owner !== null && services !== null,
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Sign in to load custom cards.");
      const token = await ownerBearer(services, owner);
      const res = await services.api.listCustomCards(
        token,
        { limit: 100, includeArchived: true },
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Could not load custom cards.");
      }
      return res.data;
    },
  });

  const getToken = useCallback(async () => {
    if (!owner || !services) throw new Error("Sign in required.");
    const tok = await ownerBearer(services, owner);
    setBearer(tok);
    return tok;
  }, [owner, services]);

  const source = useMemo<CustomCardsStudioSource>(
    () => ({
      mode: "connected",
      apiOrigin: services?.api.origin ?? "",
      bearer,
      cards: vaultQuery.data?.items ?? [],
      activeCount: vaultQuery.data?.activeCount ?? null,
      activeLimit: vaultQuery.data?.activeLimit ?? null,
      isLoading: vaultQuery.isLoading,
      compile: async (input) => {
        if (!services) return null;
        try {
          const res = await services.api.compileCustomCard(await getToken(), input);
          return res.status === "success" ? res.data : null;
        } catch {
          return null;
        }
      },
      standardize: async (input) => {
        if (!services) {
          return {
            ok: false,
            message: "Spellwake is unavailable right now. Try again in a moment.",
          };
        }
        try {
          const res = await services.api.standardizeCustomCard(
            await getToken(),
            input,
          );
          if (res.status === "success") {
            return { ok: true, data: res.data };
          }
          if (res.status === "fail" && res.data.rate === "limited") {
            return {
              ok: false,
              message: "Too many phrasing requests. Try again in a moment.",
            };
          }
          return {
            ok: false,
            message:
              res.status === "error"
                ? friendlyErrorMessage(
                    res.message,
                    "Couldn’t rewrite phrasing right now.",
                  )
                : "Couldn’t rewrite phrasing right now.",
          };
        } catch {
          return {
            ok: false,
            message: "Card phrasing assistant isn’t available right now.",
          };
        }
      },
      listCardDecks: async (cardId) => {
        if (!services) return [];
        try {
          const res = await services.api.listCustomCardDecks(
            await getToken(),
            cardId,
          );
          return res.status === "success" ? res.data.items : [];
        } catch {
          return [];
        }
      },
      saveCard: async (input) => {
        if (!services) {
          return {
            ok: false,
            message: "Spellwake is unavailable right now. Try again in a moment.",
          };
        }
        try {
          const token = await getToken();
          const req = {
            requestId: crypto.randomUUID(),
            expectedRevisionId: input.expectedRevisionId,
            layout: input.layout,
            rarity: input.rarity,
            faces: input.faces,
            primaryPrinting: input.primaryPrinting,
            visualFrameAccents: input.visualFrameAccents,
            flavorTexts: input.flavorTexts,
            collectorNote: input.collectorNote,
            art: input.art,
            ...(input.setPlugin ? { setPlugin: input.setPlugin } : {}),
            ...(input.confirmRemoveFromDecks
              ? { confirmRemoveFromDecks: true }
              : {}),
          };
          const res = input.cardId
            ? await services.api.saveCustomCardRevision(token, input.cardId, req)
            : await services.api.createCustomCard(token, req);
          if (res.status === "success") {
            void queries.invalidateQueries({ queryKey: ["custom-cards-vault"] });
            void queries.invalidateQueries({
              queryKey: ["open-play-builder-custom-cards"],
            });
            if (input.cardId) {
              void queries.invalidateQueries({ queryKey: ["decks"] });
              void queries.invalidateQueries({ queryKey: ["deck"] });
            }
            return {
              ok: true,
              cardId: res.data.customCardId,
              revisionId: res.data.revisionId,
              compile: res.data.compile,
              ...(res.data.removedFromDecks &&
              res.data.removedFromDecks.length > 0
                ? { removedFromDecks: res.data.removedFromDecks }
                : {}),
            };
          }
          const unplayableInDecks =
            res.status === "fail" && res.data.decks === "unplayable_in_decks";
          const msg =
            res.status === "fail"
              ? friendlyFailMessage(res.data, "Couldn’t save custom card.")
              : friendlyErrorMessage(res.message, "Couldn’t save custom card.");
          return {
            ok: false,
            message: msg,
            ...(unplayableInDecks ? { unplayableInDecks: true } : {}),
          };
        } catch {
          return {
            ok: false,
            message: "Couldn’t connect. Check your connection and try again.",
          };
        }
      },
      archiveCard: async (cardId, archived) => {
        if (!services) return false;
        try {
          const res = await services.api.archiveCustomCard(await getToken(), cardId, {
            requestId: crypto.randomUUID(),
            archived,
          });
          if (res.status === "success") {
            void queries.invalidateQueries({ queryKey: ["custom-cards-vault"] });
            return true;
          }
          return false;
        } catch {
          return false;
        }
      },
      deleteCard: async (cardId) => {
        if (!services) return null;
        try {
          const res = await services.api.deleteCustomCard(
            await getToken(),
            cardId,
            crypto.randomUUID(),
          );
          if (res.status === "success") {
            void queries.invalidateQueries({ queryKey: ["custom-cards-vault"] });
            return res.data.disposition ?? "deleted";
          }
          return null;
        } catch {
          return null;
        }
      },
      importVision: async ({ sourceKind, imageDataUrl }) => {
        if (!services) {
          return { ok: false, message: "Sign in to scan a card image." };
        }
        try {
          const res = await services.api.importCustomCardVision(await getToken(), {
            sourceKind,
            imageDataUrl,
          });
          if (res.status === "success") {
            return { ok: true, data: res.data };
          }
          if (res.status === "fail") {
            const firstKey = Object.keys(res.data)[0];
            const reason = firstKey ? res.data[firstKey] : undefined;
            if (firstKey === "rate" || reason === "limited") {
              return {
                ok: false,
                message: "Too many imports right now. Wait a moment and try again.",
              };
            }
            if (reason === "could_not_extract_card") {
              return {
                ok: false,
                message:
                  "Couldn’t read card fields from this image. Try a sharper crop or enter the card manually.",
              };
            }
            if (firstKey === "image") {
              return {
                ok: false,
                message: "This image format or size isn’t supported.",
              };
            }
            return {
              ok: false,
              message: "Couldn’t import this image. Try again or enter the card manually.",
            };
          }
          return {
            ok: false,
            message: friendlyErrorMessage(
              res.message,
              "Card scanning is unavailable right now.",
            ),
          };
        } catch (err) {
          return {
            ok: false,
            message: friendlyErrorMessage(
              err instanceof Error ? err.message : null,
              "Card scanning is unavailable right now.",
            ),
          };
        }
      },
      playtestCard: async ({ customCardRevisionId, setPlugin }) => {
        if (!services) {
          return {
            ok: false,
            message: "Sign in to test custom cards.",
          };
        }
        try {
          const res = await services.api.playtestCustomCard(await getToken(), {
            requestId: crypto.randomUUID(),
            customCardRevisionId,
            ...(setPlugin ? { setPlugin } : {}),
          });
          if (res.status === "success") {
            return { ok: true, data: res.data };
          }
          if (res.status === "fail") {
            if (res.data.card === "not_playable") {
              return {
                ok: false,
                message: "This card isn’t playable in the rules engine yet.",
              };
            }
            if (res.data.card === "layout_not_playtestable") {
              return {
                ok: false,
                message: "This card layout can’t be playtested in a deck.",
              };
            }
            if (res.data.match) {
              return {
                ok: false,
                message:
                  "Finish or concede your active match before starting a card test.",
              };
            }
            if (res.data.bot) {
              return { ok: false, message: res.data.bot };
            }
            return {
              ok: false,
              message: friendlyFailMessage(
                res.data,
                "Couldn’t start a test match right now.",
              ),
            };
          }
          return {
            ok: false,
            message: friendlyErrorMessage(
              res.message,
              "Couldn’t start a test match right now.",
            ),
          };
        } catch (err) {
          return {
            ok: false,
            message: friendlyErrorMessage(
              err instanceof Error ? err.message : null,
              "Couldn’t connect. Check your connection and try again.",
            ),
          };
        }
      },
    }),
    [
      services,
      bearer,
      vaultQuery.data,
      vaultQuery.isLoading,
      getToken,
      queries,
    ],
  );

  return source;
}

export function CustomCardsStudioRoute(): ReactElement {
  const source = useCustomCardsSource();
  return <CustomCardsGalleryPage source={source} />;
}

export function CustomCardBuilderRoute(): ReactElement {
  const { cardId } = useParams<{ cardId?: string }>();
  const source = useCustomCardsSource();
  const existingCard = useMemo(
    () =>
      cardId && cardId !== "new"
        ? (source.cards.find((c) => c.id === cardId) ?? null)
        : null,
    [cardId, source.cards],
  );
  return (
    <Suspense
      fallback={
        <StageEmpty>
          <EmblemLoader label="Loading card studio…" />
        </StageEmpty>
      }
    >
      <LazyCustomCardBuilderPage
        key={existingCard?.id ?? cardId ?? "new"}
        source={source}
        existingCard={existingCard}
      />
    </Suspense>
  );
}
