// TODO(legacy-ui): Legacy UI — rework onto shared obsidian-glass tokens and card/stage primitives (remove inline styles and hard-coded colors).
import { useRef, useState, type KeyboardEvent, type ReactElement } from "react";
import { Check, Layers, Lock } from "@spellwake/ui/icons";
import { ActionButton } from "@spellwake/ui";
import type { LobbyLimitedDraft } from "../../lobby/lobby-sources";
import type { Outcome } from "../../decks/deck-sources";

/**
 * Private-room Limited Draft stage rendered inside `LobbyPage` when an active
 * room draft is in progress (`limitedDraft`, `pickLimitedDraftCard`, `sealLimitedDraftPool`).
 */
export function LobbyDraftStage({
  draft,
  onOutcome,
}: {
  draft: LobbyLimitedDraft;
  onOutcome: (outcome: Outcome) => void;
}): ReactElement {
  const [selectedItemId, setSelectedItemId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [sealed, setSealed] = useState(false);
  const listRef = useRef<HTMLDivElement>(null);

  const activeChoice = draft.pack.some((c) => c.itemId === selectedItemId)
    ? selectedItemId
    : (draft.pack[0]?.itemId ?? null);

  const confirmPick = async (): Promise<void> => {
    if (!activeChoice || busy || draft.picked || draft.complete) return;
    setBusy(true);
    try {
      const outcome = await draft.pickCard(activeChoice);
      onOutcome(outcome);
      if (outcome.status === "success") setSelectedItemId(null);
    } finally {
      setBusy(false);
    }
  };

  const confirmSeal = async (): Promise<void> => {
    if (!draft.sealPool || busy || sealed) return;
    setBusy(true);
    try {
      const outcome = await draft.sealPool();
      if (outcome.status === "success") setSealed(true);
      onOutcome(outcome);
    } finally {
      setBusy(false);
    }
  };

  const onListKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (draft.pack.length === 0 || busy || draft.picked) return;
    const currentIndex = draft.pack.findIndex((c) => c.itemId === activeChoice);
    let nextIndex = -1;
    if (event.key === "ArrowRight" || event.key === "ArrowDown") {
      nextIndex = (currentIndex + 1 + draft.pack.length) % draft.pack.length;
    } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
      nextIndex = (currentIndex - 1 + draft.pack.length) % draft.pack.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = draft.pack.length - 1;
    }
    if (nextIndex < 0) return;
    event.preventDefault();
    const target = draft.pack[nextIndex];
    if (!target) return;
    setSelectedItemId(target.itemId);
    listRef.current
      ?.querySelector<HTMLElement>(`[data-draft-item="${CSS.escape(target.itemId)}"]`)
      ?.focus();
  };

  return (
    <section
      aria-label="Limited draft"
      style={{
        marginTop: "20px",
        padding: "18px 20px",
        borderRadius: "14px",
        border: "1px solid rgba(232, 196, 122, 0.36)",
        background:
          "linear-gradient(180deg, rgba(16, 22, 34, 0.72) 0%, rgba(10, 14, 22, 0.82) 100%)",
        backdropFilter: "blur(14px)",
        display: "flex",
        flexDirection: "column",
        gap: "14px",
      }}
    >
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          flexWrap: "wrap",
          gap: "12px",
        }}
      >
        <div>
          <h2
            style={{
              margin: 0,
              fontFamily: '"Lora", Georgia, serif',
              fontSize: "20px",
              fontWeight: 500,
              color: "#f7f1e6",
            }}
          >
            {draft.complete
              ? "Draft Complete"
              : `Draft Pick #${draft.step + 1}`}
          </h2>
          <p
            style={{
              margin: "4px 0 0",
              fontSize: "13.5px",
              color: "#cfc5b4",
              display: "inline-flex",
              alignItems: "center",
              gap: "6px",
            }}
          >
            <Layers size={14} aria-hidden="true" />
            <span>
              {draft.poolCount} drafted card{draft.poolCount === 1 ? "" : "s"} in
              pool
              {sealed
                ? " · Pool sealed"
                : draft.picked && !draft.complete
                  ? " · Waiting for other drafters…"
                  : ""}
            </span>
          </p>
        </div>
        <div style={{ display: "flex", gap: "10px", alignItems: "center" }}>
          {!draft.complete && (
            <ActionButton
              treatment="compact-form"
              emphasis="primary"
              icon={<Check />}
              disabled={busy || draft.picked || !activeChoice}
              pending={busy}
              onClick={() => void confirmPick()}
            >
              {draft.picked ? "Pick locked" : "Draft card"}
            </ActionButton>
          )}
          {draft.complete && draft.sealPool && (
            <ActionButton
              treatment="compact-form"
              emphasis="primary"
              icon={<Lock />}
              disabled={busy || sealed}
              pending={busy}
              onClick={() => void confirmSeal()}
            >
              {sealed ? "Pool sealed" : "Seal draft pool"}
            </ActionButton>
          )}
        </div>
      </div>

      {!draft.complete && draft.pack.length > 0 && (
        <div
          ref={listRef}
          role="listbox"
          aria-label="Current draft pack"
          onKeyDown={onListKeyDown}
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fill, minmax(136px, 1fr))",
            gap: "10px",
          }}
        >
          {draft.pack.map((card) => {
            const selected = card.itemId === activeChoice;
            return (
              <button
                key={card.itemId}
                type="button"
                role="option"
                data-draft-item={card.itemId}
                aria-selected={selected}
                tabIndex={selected ? 0 : -1}
                disabled={busy || draft.picked}
                onClick={() => setSelectedItemId(card.itemId)}
                style={{
                  appearance: "none",
                  padding: "6px",
                  borderRadius: "10px",
                  border: selected
                    ? "1.5px solid rgba(232, 196, 122, 0.92)"
                    : "1px solid rgba(248, 234, 204, 0.16)",
                  background: selected
                    ? "rgba(232, 196, 122, 0.14)"
                    : "rgba(9, 13, 21, 0.64)",
                  color: "#f7f1e6",
                  cursor: busy || draft.picked ? "default" : "pointer",
                  display: "flex",
                  flexDirection: "column",
                  gap: "6px",
                  textAlign: "left",
                  outlineColor: "#5ec7c4",
                  outlineOffset: "2px",
                }}
              >
                {card.faceUrl ? (
                  <img
                    src={card.faceUrl}
                    alt=""
                    loading="lazy"
                    style={{
                      width: "100%",
                      aspectRatio: "63 / 88",
                      objectFit: "cover",
                      borderRadius: "6px",
                    }}
                  />
                ) : (
                  <div
                    aria-hidden="true"
                    style={{
                      width: "100%",
                      aspectRatio: "63 / 88",
                      borderRadius: "6px",
                      background: "rgba(24, 31, 46, 0.9)",
                      display: "grid",
                      placeItems: "center",
                      padding: "8px",
                      fontSize: "12px",
                      textAlign: "center",
                    }}
                  >
                    {card.name}
                  </div>
                )}
                <span
                  style={{
                    fontSize: "12.5px",
                    fontWeight: 500,
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                  }}
                >
                  {card.name}
                </span>
              </button>
            );
          })}
        </div>
      )}
    </section>
  );
}
