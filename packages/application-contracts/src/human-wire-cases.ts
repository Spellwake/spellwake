/** Shared artifact test adapter; fixtures are decoded through the same public schemas/context validators. */
import { z } from "zod";
import * as c from "./index.ts";
export function validHumanFixture(
  value: unknown,
  kind: string,
  owner: string,
  context: Record<string, unknown>,
): boolean | null {
  const text = (key: string): string =>
    typeof context[key] === "string" ? context[key] : "";
  const limit = typeof context.limit === "number" ? context.limit : 100;
  const check = <T>(
    schema: z.ZodType<T>,
    validate: (v: T) => boolean = () => true,
  ): boolean => {
    const p = schema.safeParse(value);
    return p.success && validate(p.data);
  };
  switch (kind) {
    case "deck_command":
      return check(c.deckCommandSchema);
    case "social_command":
      return check(c.socialCommandSchema);
    case "economy_command":
      return check(c.economyCommandSchema);
    case "prediction_command":
      return check(c.predictionCommandSchema);
    case "source_preparation":
      return check(
        c.predictionSourcePreparationSchema,
        (v) => v.accountId === owner,
      );
    case "match_detail":
      return check(c.matchDetailSchema, (v) =>
        c.validMatchDetail(v, owner, text("matchId")),
      );
    case "match_list":
      return check(c.matchListSchema, (v) =>
        c.validProgressionPage(v, owner, null, limit),
      );
    case "game_page":
      return check(c.gamePageSchema, (v) =>
        c.validMatchPage(v, owner, text("matchId"), null, limit),
      );
    case "seat_page":
      return check(c.seatPageSchema, (v) =>
        c.validMatchPage(v, owner, text("matchId"), null, limit),
      );
    case "decision_page":
      return check(c.decisionPageSchema, (v) =>
        c.validMatchPage(v, owner, text("matchId"), null, limit),
      );
    case "credit_page":
      return check(c.creditPageSchema, (v) =>
        c.validCreditPage(
          v,
          owner,
          null,
          limit,
          text("formatId") || null,
          text("seasonId") || null,
        ),
      );
    case "daily_win_page":
      return check(c.dailyWinPageSchema, (v) =>
        c.validProgressionPage(v, owner, null, limit),
      );
    case "ballot_page":
      return check(c.ballotPageSchema, (v) =>
        c.validBallotPage(v, owner, text("seasonId"), null, limit),
      );
    case "revision_request":
      return check(c.revisionRequestSchema);
    case "replace_ballot":
      return check(c.replaceBallotSchema);
    case "ballot_ack":
      return check(c.ballotAckSchema, (v) =>
        c.validBallotAck(v, text("targetId"), {
          requestId: owner,
          setIds: [owner, text("targetId")],
        }),
      );
    case "ballot_disposition":
      return check(
        c.ballotDispositionSchema,
        (v) =>
          v.state !== "accepted" ||
          c.validBallotAck(v.response.data, text("targetId"), {
            requestId: owner,
            setIds: [owner, text("targetId")],
          }),
      );
    default:
      return null;
  }
}
