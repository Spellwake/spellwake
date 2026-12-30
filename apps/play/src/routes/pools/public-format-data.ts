import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import { useAccount } from "../../auth/AccountProvider";
import { publicFormatApiUrl } from "./format-links";

const entriesSchema = z.array(z.string());

const publicRulesSchema = z.object({
  sets: entriesSchema,
  from: z.string(),
  until: z.string(),
  noUB: z.boolean(),
  noCommander: z.boolean(),
  basicLands: z.boolean().optional(),
  baseFormatId: z.string().optional(),
  baseName: z.string().optional(),
  allow: entriesSchema,
  bans: entriesSchema,
  rarities: entriesSchema,
});

export const publicFormatRevisionSchema = z.object({
  version: z.number().int().positive(),
  name: z.string(),
  count: z.number().int().nonnegative().optional(),
  rules: publicRulesSchema.optional(),
  createdAt: z.string(),
});

export const publicFormatDataSchema = z.object({
  code: z.string(),
  name: z.string(),
  version: z.number().int().positive(),
  rules: publicRulesSchema,
  count: z.number().int().nonnegative(),
  createdAt: z.string().optional(),
  history: z.array(publicFormatRevisionSchema).default([]),
  cards: z.array(z.string()).nullable().optional(),
});

const publicFormatEnvelopeSchema = z.object({
  status: z.literal("success"),
  data: publicFormatDataSchema,
});

export type PublicFormatData = z.infer<typeof publicFormatDataSchema>;
export type PublicFormatRevision = z.infer<typeof publicFormatRevisionSchema>;

export class PublicFormatHttpError extends Error {
  readonly status: number;
  constructor(status: number) {
    super(`HTTP ${status}`);
    this.status = status;
  }
}

export function usePublicFormat(
  code: string | null | undefined,
  enabled = true,
) {
  const { services } = useAccount();
  const normalized = code?.trim().toUpperCase() ?? "";
  const apiOrigin = services?.api.origin?.replace(/\/$/, "") ?? "";
  const endpoint = normalized ? publicFormatApiUrl(normalized, apiOrigin) : "";
  const fetchUrl =
    normalized && apiOrigin
      ? `${apiOrigin}/v1/formats/custom/${encodeURIComponent(normalized)}`
      : normalized
        ? `/v1/formats/custom/${encodeURIComponent(normalized)}`
        : "";

  const query = useQuery({
    queryKey: ["public-custom-format", apiOrigin, normalized],
    enabled: enabled && Boolean(normalized),
    staleTime: 30_000,
    retry: false,
    queryFn: async ({ signal }) => {
      const response = await fetch(fetchUrl, {
        method: "GET",
        headers: { Accept: "application/json" },
        signal,
      });
      if (!response.ok) {
        throw new PublicFormatHttpError(response.status);
      }
      const body: unknown = await response.json();
      const parsed = publicFormatEnvelopeSchema.parse(body);
      return {
        format: parsed.data,
        body,
        status: response.status,
      };
    },
  });

  return {
    ...query,
    endpoint,
    fetchUrl,
    format: query.data?.format ?? null,
    rawBody: query.data?.body ?? null,
    httpStatus:
      query.data?.status ??
      (query.error instanceof PublicFormatHttpError ? query.error.status : null),
    notFound:
      query.error instanceof PublicFormatHttpError && query.error.status === 404,
  };
}
