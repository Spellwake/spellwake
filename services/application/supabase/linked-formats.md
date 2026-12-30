# Linked formats

A format code identifies a creator's format. Each save creates an immutable revision. Linked accounts follow the newest revision. Existing decks and events retain their selected revision. The app refreshes the library on focus and every minute while visible.

Unlinking removes only the caller's library entry. Removing the original retires its code and removes the links for all accounts. Existing deck and event snapshots remain available by revision ID.

## Read a shared format

Anyone with a code can read the current rules and previous revisions without a player account. Use the project's Supabase publishable key for the gateway. No service key is needed.

```sh
curl "$SUPABASE_URL/rest/v1/rpc/lookup_format" \
  -H "apikey: $SUPABASE_PUBLISHABLE_KEY" \
  -H "Content-Type: application/json" \
  -d '{"code":"AB12CD34-1234","card_offset":0}'
```

Replace the example code with the creator's code. The response includes the format name, version, rules, card count and revision history. Unknown codes, retired codes and nonexistent versions return JSON null.

- Omit `version_number` for the latest version. Supply a history entry's version number for that revision.
- Omit `card_offset` for metadata only. Set it to zero to receive the first 100 eligible card names. Increment by 100 until the count is reached. Pin the version for subsequent pages so edits cannot shift the results.

## Upgrade

Apply the linked formats migration after the Open Play card pool migration and before releasing the UI. Each existing revision starts its own history at version 1. Earlier saves did not record parent relationships, so the migration cannot safely reconstruct them. Existing codes on active formats remain valid. Archived snapshots stay pinned and do not become publicly discoverable.
