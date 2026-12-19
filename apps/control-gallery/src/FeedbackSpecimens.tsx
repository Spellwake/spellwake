import { EmptyState } from "@spellwake/ui";
import { DeckNoMatches } from "./specimens";
import type { View } from "./references";
import type { ControlUse } from "./UsageMap";

export const emptyStateUse: ControlUse = {
  id: "empty",
  name: "Empty state",
  approvedCount: 29,
  description:
    "Empty collections, filtered results, personal lists, standings and table conversations.",
  screens: ["CP-05", "DL-04:matches", "CM-05:empty"],
};
export const feedbackUses: ControlUse[] = [emptyStateUse];

export function FeedbackSpecimen({
  view,
  clearFilters,
}: {
  view: View;
  clearFilters: () => void;
}) {
  const chat = view.startsWith("CM-05"),
    packs = view === "CP-05";
  return (
    <div
      className={
        "preference-stage feedback-stage " +
        (chat ? "chat-feedback" : packs ? "packs-feedback" : "library-feedback")
      }
    >
      <div
        data-specimen
        className={packs ? "empty-packs" : "message-example"}
      >
        {packs ? (
          <EmptyState treatment="panel" title="No packs yet" />
        ) : view === "DL-04:matches" ? (
          <DeckNoMatches clearFilters={clearFilters} />
        ) : (
          <EmptyState treatment="quiet" title="No messages yet." />
        )}
      </div>
    </div>
  );
}
