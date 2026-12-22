/** Only for idempotent, mounted queries. Keep the last good result through an outage. */
export const recoverRead = {
  retry: 3,
  retryDelay: (attempt: number) => Math.min(4000, 500 * 2 ** attempt),
  refetchOnReconnect: true,
  refetchInterval: ({ state }: { state: { status: string } }) =>
    state.status === "error" ? 15_000 : false as const,
};
