import { usernameSchema } from "@spellwake/application-contracts";

/**
 * The rules of account entry that need no network: what counts as an email or
 * a username, and how each failure is worded. The wording is the approved copy.
 */
export const RESEND_WAIT_SECONDS = 15;
export const CODE_LENGTH = 6;

/**
 * Common throwaway / disposable inbox domains blocked at signup.
 * Mirrors `app.disposable_email_domain` in Postgres; personal privacy relays
 * (e.g. Apple Hide My Email) are intentionally NOT blocked.
 */
const DISPOSABLE_EMAIL_DOMAINS: ReadonlySet<string> = new Set([
  "10minutemail.com",
  "10minutemail.net",
  "10minutemail.org",
  "20minutemail.com",
  "33mail.com",
  "burnermail.io",
  "crazymailing.com",
  "deadaddress.com",
  "discard.email",
  "discardmail.com",
  "discardmail.de",
  "disposableemailaddresses.com",
  "dispostable.com",
  "dropmail.me",
  "emailondeck.com",
  "emailtemporaneo.it",
  "fakeinbox.com",
  "fakemail.net",
  "fakemailgenerator.com",
  "getairmail.com",
  "getnada.com",
  "grr.la",
  "guerrillamail.biz",
  "guerrillamail.com",
  "guerrillamail.de",
  "guerrillamail.info",
  "guerrillamail.net",
  "guerrillamail.org",
  "guerrillamailblock.com",
  "harakirimail.com",
  "inboxbear.com",
  "inboxkitten.com",
  "jetable.org",
  "mailcatch.com",
  "maildrop.cc",
  "maildu.de",
  "mailinator.com",
  "mailinator.net",
  "mailinator.org",
  "mailinator2.com",
  "mailnesia.com",
  "mailnull.com",
  "mailsac.com",
  "mailtemp.info",
  "mintemail.com",
  "moakt.com",
  "moakt.ws",
  "mohmal.com",
  "mytemp.email",
  "nada.email",
  "nada.ltd",
  "pokemail.net",
  "sharklasers.com",
  "spam4.me",
  "spambox.us",
  "spamfree24.org",
  "spamgourmet.com",
  "spamherelots.com",
  "spamhole.com",
  "spamspot.com",
  "temp-mail.io",
  "temp-mail.org",
  "temp-mail.ru",
  "tempail.com",
  "tempemail.net",
  "tempinbox.com",
  "tempmail.com",
  "tempmail.de",
  "tempmail.net",
  "tempmail.plus",
  "tempmailo.com",
  "tempr.email",
  "throwawaymail.com",
  "tmpmail.net",
  "tmpmail.org",
  "trash-mail.com",
  "trashmail.at",
  "trashmail.com",
  "trashmail.de",
  "trashmail.me",
  "trashmail.net",
  "trashmail.org",
  "wegwerfmail.de",
  "wegwerfmail.net",
  "wegwerfmail.org",
  "yopmail.com",
  "yopmail.fr",
  "yopmail.net",
]);

/** Returns true when the email's domain (or parent domain) is a known disposable inbox. */
export function isDisposableEmailDomain(raw: string): boolean {
  const cleaned = raw.trim().toLowerCase();
  const at = cleaned.indexOf("@");
  if (at <= 0 || at === cleaned.length - 1) return false;
  const domain = cleaned.slice(at + 1);
  if (DISPOSABLE_EMAIL_DOMAINS.has(domain)) return true;
  for (const blocked of DISPOSABLE_EMAIL_DOMAINS) {
    if (domain.endsWith(`.${blocked}`)) return true;
  }
  return false;
}

/**
 * Canonicalize an email address for alias deduplication (mirrors `app.normalize_email`):
 * trims, lowercases, maps `googlemail.com` to `gmail.com`, strips `+tag` subaddressing,
 * and strips dots from Gmail local parts.
 */
export function normalizeEmail(raw: string): string {
  const cleaned = raw.trim().toLowerCase();
  const at = cleaned.indexOf("@");
  if (at <= 0 || at === cleaned.length - 1) return cleaned;
  let local = cleaned.slice(0, at);
  let domain = cleaned.slice(at + 1);
  if (domain === "googlemail.com") domain = "gmail.com";
  const plus = local.indexOf("+");
  if (plus > 0) local = local.slice(0, plus);
  if (domain === "gmail.com") local = local.replace(/\./g, "");
  return `${local}@${domain}`;
}

/** Why an email cannot be sent a code, or null when it can. */
export function emailProblem(raw: string): string | null {
  const email = raw.trim();
  if (
    email.length === 0 ||
    email.length > 254 ||
    !/^[^\s@]+@[^\s@.]+(\.[^\s@.]+)+$/.test(email)
  ) {
    return "Enter a valid email address.";
  }
  if (isDisposableEmailDomain(email)) {
    return "Please use a permanent email address.";
  }
  return null;
}

/** Why a username cannot be registered, or null when its shape is allowed. */
export function usernameProblem(raw: string): string | null {
  return usernameSchema.safeParse(raw).success
    ? null
    : "Use 3–24 letters, numbers or underscores.";
}

/**
 * How the server's answer to a registration reads on the username field.
 * Anything it does not explain is a passive notice, not a field error.
 */
export function registrationProblem(
  errors: Readonly<Record<string, string>>,
): { field: string } | { notice: string } {
  if (errors["username"] === "unavailable")
    return { field: "That username is taken." };
  if (errors["username"] === "inappropriate")
    return { field: "Please choose a different username." };
  if (errors["username"] === "invalid")
    return { field: "Use 3–24 letters, numbers or underscores." };
  if (errors["email"] === "unavailable")
    return { notice: "An account already exists for this email address." };
  if (errors["email"] === "disposable")
    return { notice: "Please use a permanent email address." };
  return { notice: "Couldn’t create account." };
}
