import { useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useAccount } from "../auth/AccountProvider";
import { matchCustomPrefix } from "../data/match-sideboard";
import { useDeckLabels } from "../data/catalogue";
import type { Sideboard } from "./match-sources";
import { matchPrint } from "./match-prints";
import {
  changed,
  retrySideboardRevision,
  samePool,
  sideboardCards,
  withSideboard,
  type SideboardCard,
} from "./sideboard";

type Attempt = {
  savedForDecisionId: string;
  savedRevisionId: string | null;
  pending: boolean;
  failure: string | null;
};

/** The match owns its selections. No library enumeration, save or restoration. */
export function useConnectedSideboard({
  decisionId,
  answer,
}: {
  decisionId: string | null;
  answer: (revisionId: string) => Promise<boolean>;
}): { revisionId: string | null; sideboard: Sideboard | null } {
  const { state, services } = useAccount();
  const owner = state.status === "ready" ? state.session : null;
  const pool = useQuery({
    queryKey: [
      "match-sideboard",
      owner?.accountId,
      owner?.sessionId,
      decisionId,
    ],
    enabled: !!decisionId && !!owner && !!services,
    staleTime: Infinity,
    queryFn: ({ signal }) => {
      if (!decisionId || !services)
        throw new Error("Missing sideboard decision.");
      return services.matchSideboard.read(decisionId, signal);
    },
  });
  const entries = pool.data?.entries;
  const labels = useDeckLabels(
    entries?.filter((e) => !e.definitionId.startsWith(matchCustomPrefix)) ?? [],
  );
  const cards = useMemo(() => {
    if (!entries || !labels.data) return null;
    const definitions = new Map(labels.data.cards.map((c) => [c.id, c]));
    return sideboardCards(entries, (id) =>
      id.startsWith(matchCustomPrefix)
        ? pool.data?.customNames[id.slice(matchCustomPrefix.length)]
        : definitions.get(id)?.name,
    ).map((card) => {
      const id = card.key.split("/")[0]!;
      const facts = pool.data?.cardFacts?.[id];
      const definition = facts ?? definitions.get(id);
      return {
        ...card,
        typeLine: definition?.typeLine ?? "",
        manaValue: definition?.manaValue ?? 0,
        colors: definition?.colors ?? [],
        cost: Array.from((facts?.manaCost ?? "").matchAll(/\{([^}]+)\}/g), (m) => m[1]!),
      };
    });
  }, [entries, labels.data, pool.data]);
  const prints = useMemo(
    () =>
      new Map(
        labels.data?.printings.map((p) => [p.id, matchPrint(p)] as const),
      ),
    [labels.data],
  );
  const [attempt, setAttempt] = useState<Attempt | null>(null);
  const inFlight = useRef<string | null>(null);
  const current = attempt?.savedForDecisionId === decisionId ? attempt : null;
  const retry = retrySideboardRevision(current, decisionId);
  const revisionId = pool.data?.revisionId ?? null;
  if (!decisionId || !services || !owner)
    return { revisionId: null, sideboard: null };

  async function submit(chosen?: readonly SideboardCard[]) {
    if (
      !services ||
      !decisionId ||
      !entries ||
      !revisionId ||
      !cards ||
      inFlight.current === decisionId
    )
      return;
    inFlight.current = decisionId;
    const record = (
      savedRevisionId: string | null,
      pending: boolean,
      failure: string | null,
    ) =>
      setAttempt({
        savedForDecisionId: decisionId,
        savedRevisionId,
        pending,
        failure,
      });
    record(retry, true, null);
    let selected = retry;
    try {
      if (!selected && chosen && changed(cards, chosen)) {
        const list = withSideboard(entries, chosen);
        if (!samePool(entries, list)) {
          record(null, false, "Only cards already in this deck can be moved.");
          return;
        }
        selected = await services.matchSideboard.prepare(
          decisionId,
          revisionId,
          list,
        );
      }
      const accepted = await answer(selected ?? revisionId);
      record(
        accepted ? null : selected,
        false,
        accepted ? null : "Couldn’t start the next game. Try again.",
      );
    } catch {
      record(
        selected,
        false,
        selected
          ? "Couldn’t start the next game. Try again."
          : "Couldn’t prepare your sideboard. Try again.",
      );
    } finally {
      if (inFlight.current === decisionId) inFlight.current = null;
    }
  }
  const failed = pool.isError || labels.isError;
  return {
    revisionId,
    sideboard: {
      cards,
      prints,
      minimumMain: pool.data?.minimumMain ?? 0,
      fixedSize: pool.data?.fixedSize ?? false,
      use: (chosen) => void submit(chosen),
      pending:
        !!current?.pending ||
        (failed && (pool.isFetching || labels.isFetching)),
      failure: failed
        ? "Couldn’t load the match deck."
        : (current?.failure ?? null),
      ...(failed &&
        !cards && {
          retryRead: () => {
            void (pool.isError ? pool.refetch() : labels.refetch());
          },
        }),
      ...(retry && {
        retryStart: () => void submit(),
        edit: () => setAttempt(null),
      }),
    },
  };
}
