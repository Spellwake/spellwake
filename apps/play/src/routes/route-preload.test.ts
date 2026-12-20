import { describe, expect, it } from "bun:test";
import { retryPreloadStylesheet } from "./route-preload";

type MockLink = {
  rel: string;
  href: string;
  crossOrigin: string | null;
  sheet: object | null;
  onload: (() => void) | null;
  onerror: (() => void) | null;
  removed: boolean;
  getAttribute: (name: string) => string | null;
  remove: () => void;
};

function makeLink(href: string, sheet: object | null = null): MockLink {
  const link: MockLink = {
    rel: "stylesheet",
    href,
    crossOrigin: "anonymous",
    sheet,
    onload: null,
    onerror: null,
    removed: false,
    getAttribute(name: string) {
      return name === "href" ? link.href : null;
    },
    remove() {
      link.removed = true;
    },
  };
  return link;
}

describe("retryPreloadStylesheet", () => {
  it("clones a failed stylesheet link with a retry query param and removes the stale tag on load", async () => {
    const failed = makeLink("/assets/HostTableDialog-abc123.css", null);
    const appended: MockLink[] = [];
    const doc = {
      head: {
        appendChild(node: MockLink) {
          appended.push(node);
          return node;
        },
      },
      querySelectorAll() {
        return [failed];
      },
      createElement() {
        return makeLink("", null);
      },
    } as unknown as Document;

    retryPreloadStylesheet(
      new Error("Unable to preload CSS for /assets/HostTableDialog-abc123.css"),
      doc,
    );

    await new Promise((resolve) => setTimeout(resolve, 380));
    expect(appended).toHaveLength(1);
    expect(appended[0]?.href).toBe(
      "/assets/HostTableDialog-abc123.css?css_retry=1",
    );
    expect(appended[0]?.crossOrigin).toBe("anonymous");

    appended[0]?.onload?.();
    expect(failed.removed).toBe(true);
  });

  it("retries up to the backoff schedule when the first retry also errors", async () => {
    const failed = makeLink("/assets/MatchRoute-def456.css", null);
    const appended: MockLink[] = [];
    const doc = {
      head: {
        appendChild(node: MockLink) {
          appended.push(node);
          return node;
        },
      },
      querySelectorAll() {
        return [failed];
      },
      createElement() {
        return makeLink("", null);
      },
    } as unknown as Document;

    retryPreloadStylesheet(
      new Error("Unable to preload CSS for /assets/MatchRoute-def456.css"),
      doc,
    );

    await new Promise((resolve) => setTimeout(resolve, 380));
    expect(appended).toHaveLength(1);
    appended[0]?.onerror?.();
    expect(appended[0]?.removed).toBe(true);
    expect(failed.removed).toBe(false);

    await new Promise((resolve) => setTimeout(resolve, 880));
    expect(appended).toHaveLength(2);
    expect(appended[1]?.href).toBe(
      "/assets/MatchRoute-def456.css?css_retry=2",
    );
    appended[1]?.onload?.();
    expect(failed.removed).toBe(true);
  });
});
