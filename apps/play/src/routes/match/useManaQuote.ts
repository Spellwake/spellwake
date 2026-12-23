import { followDecisionRead } from "../../match/decision-read";
import { useEffect, useMemo, useState } from "react";
import type { PlayerManaQuote, PlayerManaQuoteRequest } from "@spellwake/application-contracts";
import type { ReadyMatch } from "../../match/match-sources";

type Input = Extract<
  PlayerManaQuote["offer"]["action"],
  { kind: "activate-hybrid-mana" | "activate-mana-with-payment" | "activate-mana-with-cost-objects" }
> | null;

/** Keep old replies out of a newer input, even after undo or reconnect. */
export function useManaQuote(source: ReadyMatch, input?: Input) {
  const { quoteMana, snapshot: { basis, viewerSeatId } } = source;
  const action = !input
    ? null
    : input.kind === "activate-mana-with-cost-objects"
      ? {
          kind: "activate-mana-with-cost-objects" as const,
          source: input.source,
          ability: input.ability,
          objects: input.objects,
          ...(input.payment ? { payment: input.payment } : {}),
        }
      : {
          kind: "activate-mana-with-payment" as const,
          source: input.source,
          ability: input.ability,
          payment: input.payment,
        };
  const payload = action ? JSON.stringify({ viewerSeatId, command: { basis, action } }) : null;
  const query = useMemo(() => payload ? { payload, quoteMana } : null, [payload, quoteMana]);
  const [answer, setAnswer] = useState<{ query: typeof query; offer: PlayerManaQuote["offer"] | null }>();
  useEffect(() => {
    if (!query) return;
    let stop: (() => void) | undefined;
    const timer = setTimeout(() => {
      const request: PlayerManaQuoteRequest = JSON.parse(query.payload);
      request.command.requestId = crypto.randomUUID();
      if (!query.quoteMana) return;
      const quote = query.quoteMana;
      stop = followDecisionRead(signal => quote(request, signal), offer => setAnswer({ query, offer }));
    }, 120);
    return () => { clearTimeout(timer); stop?.(); };
  }, [query]);
  const current = answer?.query === query ? answer : undefined;
  return { offer: current?.offer, failed: current?.offer === null };
}
