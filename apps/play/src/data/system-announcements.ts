import type { SupabaseClient } from "@supabase/supabase-js";
import { identifierSchema } from "@spellwake/application-contracts";
import { z } from "zod";

const instant = z.iso.datetime({ offset: true });
const subjectSchema = z.strictObject({
  action: z.enum([
    "Banned",
    "Restricted",
    "Now legal",
    "Added",
    "Removed",
    "Watching",
    "Off watchlist",
    "Rotated out",
    "Rotated in",
  ]),
  name: z.string().trim().min(1),
  printingId: z.uuid().nullable(),
  code: z
    .string()
    .regex(/^[A-Z0-9]{2,8}$/)
    .nullable(),
});
export type AnnouncementSubject = z.infer<typeof subjectSchema>;

const announcementSchema = z.strictObject({
  id: identifierSchema,
  title: z.string().trim().min(1).max(320),
  summary: z.string().trim().min(1).max(4000),
  kind: z.enum([
    "announcement",
    "ban_update",
    "format_update",
    "rotation",
    "season_reveal",
    "watchlist_update",
    "supply_vote",
  ]),
  formatKey: z.string().nullable(),
  printingId: z.uuid().nullable(),
  publishAt: instant,
  effectiveAt: instant.nullable(),
  closesAt: instant.optional(),
  reveal: z
    .strictObject({
      items: z.array(subjectSchema).max(100),
      summaryInItems: z.boolean(),
      brackets: z.boolean(),
    })
    .optional(),
});
export type Announcement = z.infer<typeof announcementSchema>;

export function announcementClient(client: SupabaseClient) {
  const app = client.schema("app");
  return {
    async pending(accountId: string, signal: AbortSignal) {
      const { data, error } = await app
        .rpc("read_my_system_announcements")
        .abortSignal(signal);
      if (error) throw new Error("Announcements unavailable.");
      return z
        .strictObject({
          accountId: z.literal(accountId),
          items: z.array(announcementSchema).max(10),
          olderIds: z.array(identifierSchema).default([]),
        })
        .parse(data);
    },
    async dismissBatch(accountId: string, ids: string[]) {
      const { data, error } = await app.rpc(
        "acknowledge_system_announcement_batch",
        {
          p_account: accountId,
          p_ids: ids,
        },
      );
      if (error || data !== true)
        throw new Error("Couldn’t dismiss announcement batch.");
    },
    async acknowledge(accountId: string, id: string) {
      const { data, error } = await app.rpc("acknowledge_system_announcement", {
        p_account: accountId,
        p_id: id,
      });
      if (error || data !== true)
        throw new Error("Couldn’t save announcement receipt.");
    },
  };
}
