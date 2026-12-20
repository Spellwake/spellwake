/** Take the most recent eligible IDs from one chronological chat, up to the API limit. */
export function recentReportMessageIds<T extends { id: string }>(
  messages: readonly T[],
  isReportedMessage: (message: T) => boolean,
): string[] {
  const ids = new Set<string>();
  for (let i = messages.length - 1; i >= 0 && ids.size < 10; i--) {
    const message = messages[i];
    if (message && isReportedMessage(message)) ids.add(message.id);
  }
  return Array.from(ids).reverse();
}
