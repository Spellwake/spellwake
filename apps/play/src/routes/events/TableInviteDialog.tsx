import { useEffect, useState, type ReactElement } from "react";
import { useQuery } from "@tanstack/react-query";
import { ActionButton, Dialog, TextField, toast } from "@spellwake/ui";
import { Check, Copy } from "@spellwake/ui/icons";
import { useAccount } from "../../auth/AccountProvider";
import { useSocialPeople } from "../../data/social";
import { tableInviteAddress } from "../../data/table-invite";
import type { TableSummary, TableParticipantPreview } from "./tables-types";
import * as s from "./table-invite.css";

export function TableInviteDialog({
  table,
  participants,
  onClose,
}: {
  table: TableSummary;
  participants: readonly TableParticipantPreview[];
  onClose: () => void;
}): ReactElement {
  const { state, services } = useAccount();
  const owner = state.status === "ready" ? state.session : null;
  const [search, setSearch] = useState("");
  const [sending, setSending] = useState<string | null>(null);
  const [sent, setSent] = useState<readonly string[]>([]);
  const [copied, setCopied] = useState(false);
  const people = useSocialPeople("threads", "", true);
  const { hasNextPage, fetchNextPage, isFetching, isFetchNextPageError } =
    people;
  useEffect(() => {
    if (hasNextPage && !isFetching && !isFetchNextPageError)
      void fetchNextPage();
  }, [fetchNextPage, hasNextPage, isFetching, isFetchNextPageError]);

  const info = useQuery({
    queryKey: ["table-invite", table.id, owner?.sessionId, table.visibility],
    enabled: Boolean(services && owner?.accountId && table.isHost),
    gcTime: 0,
    retry: 1,
    queryFn: async ({ signal }) => {
      const result = await services?.tableInvites.preview(
        { eventId: table.id, inviteCode: null },
        signal,
      );
      if (
        result?.state !== "seated" ||
        result.visibility !== table.visibility ||
        (table.visibility === "invite_only" && !result.inviteCode)
      )
        throw new Error("Link unavailable.");
      return result;
    },
  });
  const link = info.data
    ? tableInviteAddress(window.location.origin, import.meta.env.BASE_URL, {
        eventId: table.id,
        inviteCode: info.data.inviteCode,
      })
    : "";
  const friends = (people.data?.pages ?? [])
    .flatMap((page) => page.items)
    .filter(
      (person) =>
        person.relationship === "friend" &&
        !person.isBlocked &&
        !person.isDeleted,
    )
    .sort((a, b) => a.username.localeCompare(b.username));
  const shown = friends.filter((person) =>
    person.username.toLowerCase().includes(search.trim().toLowerCase()),
  );
  const full =
    Math.max(table.filledSeats, participants.length) >= table.targetSeats;

  async function copy() {
    if (!link) return;
    try {
      await navigator.clipboard.writeText(link);
      setCopied(true);
    } catch {
      toast.error("Select the link and copy it manually.");
    }
  }
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 1800);
    return () => clearTimeout(timer);
  }, [copied]);

  async function invite(id: string) {
    if (!services || sending || full) return;
    setSending(id);
    try {
      await services.tableInvites.send(table.id, id);
      setSent((ids) => [...ids, id]);
    } catch {
      toast.error("Couldn’t send the invitation.");
    } finally {
      setSending(null);
    }
  }

  return (
    <Dialog open onClose={onClose} title="Invite to table">
      <div className={s.body}>
        <div>
          <span className={s.label} aria-hidden="true">
            Invite link
          </span>
          <div className={s.row}>
            <div className={s.fill}>
              <TextField
                id="table-invite-url"
                label="Invite link"
                hideLabel
                readOnly
                value={link}
                onValueChange={() => {}}
                onFocus={(e) => e.currentTarget.select()}
                onClick={(e) => e.currentTarget.select()}
                placeholder={info.isError ? "Link unavailable" : "Loading…"}
              />
            </div>
            {info.isError ? (
              <ActionButton
                treatment="form"
                onClick={() => void info.refetch()}
              >
                Retry
              </ActionButton>
            ) : (
              <ActionButton
                treatment="form"
                emphasis="primary"
                disabled={!link}
                icon={copied ? <Check size={16} /> : <Copy size={16} />}
                onClick={() => void copy()}
              >
                {copied ? "Copied" : "Copy"}
              </ActionButton>
            )}
          </div>
        </div>
        <section aria-label="Invite friends" className={s.friends}>
          <h3 className={s.label}>Friends</h3>
          {friends.length > 5 && (
            <TextField
              label="Find a friend"
              type="search"
              hideLabel
              placeholder="Find a friend…"
              value={search}
              onValueChange={setSearch}
            />
          )}
          <div className={s.list}>
            {shown.map((person) => {
              const seated = participants.some(
                (p) => p.accountId === person.id,
              );
              const invited =
                sent.includes(person.id) ||
                info.data?.invited.includes(person.id);
              return (
                <div key={person.id} className={s.friend}>
                  <span className={s.name}>{person.username}</span>
                  {seated || invited || full ? (
                    <span className={s.muted}>
                      {seated ? "At table" : invited ? "Invited" : "Table full"}
                    </span>
                  ) : (
                    <ActionButton
                      treatment="compact-form"
                      disabled={Boolean(sending) || !info.data}
                      pending={sending === person.id}
                      aria-label={`Invite ${person.username}`}
                      onClick={() => void invite(person.id)}
                    >
                      Invite
                    </ActionButton>
                  )}
                </div>
              );
            })}
            {people.isError ? (
              <ActionButton
                treatment="compact-form"
                onClick={() => void people.refetch()}
              >
                Retry friends
              </ActionButton>
            ) : (
              !shown.length && (
                <span className={s.muted}>
                  {people.isPending || hasNextPage
                    ? "Loading…"
                    : friends.length
                      ? "No matching friends"
                      : "No friends yet"}
                </span>
              )
            )}
          </div>
        </section>
      </div>
    </Dialog>
  );
}
