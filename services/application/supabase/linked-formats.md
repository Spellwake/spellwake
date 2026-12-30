# Linked formats

A format code identifies a creator's format. Each save creates an immutable revision. Linked accounts follow the newest revision. Existing decks and events retain their selected revision. The app refreshes the library on focus and every minute while visible.

Unlinking removes only the caller's library entry. Removing the original retires its code and removes the links for all accounts. Existing deck and event snapshots remain available by revision ID.

## Read a shared format

Anyone with a format code can read the current rules, revision history, and eligible card names without a player account or API key:

```sh
curl "https://api.spellwake.com/v1/formats/custom/AB12CD34-1234"
```

Replace the example code with the creator's code. The response includes the format code, name, version, rules, card count, and revision history. Unknown codes, retired codes, and nonexistent versions return HTTP 404.

- Omit `version` for the latest version. Pass `?version=1` to read a specific historical revision.
- Omit `offset` for metadata only. Pass `?offset=0` to receive the first 100 eligible card names, and increment by 100 until the count is reached. Pin `version` across pages so edits cannot shift results mid-pagination.

## Upgrade

Apply the linked formats migration after the Open Play card pool migration and before releasing the UI. Each existing revision starts its own history at version 1. Earlier saves did not record parent relationships, so the migration cannot safely reconstruct them. Existing codes on active formats remain valid. Archived snapshots stay pinned and do not become publicly discoverable.
