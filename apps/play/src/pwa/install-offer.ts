import { mobilePlatform, standalone, webHost } from "./runtime";

interface InstallPrompt extends Event {
  prompt(): Promise<void>;
  userChoice: Promise<{ outcome: "accepted" | "dismissed" }>;
}

// One browser prompt per document, shared across sign-in, navigation and the
// account menu. A dismissal consumes it. Only a new browser event can rearm it.
type Offer = "manual" | "ready" | "pending" | "installed";
let offer: Offer = "manual";
let prompt: InstallPrompt | null = null;
const subscribers = new Set<() => void>();

export function readOffer(): Offer {
  return offer;
}

export function watchOffer(update: () => void) {
  subscribers.add(update);
  return () => {
    subscribers.delete(update);
  };
}

function publish(value: Offer) {
  offer = value;
  for (const update of subscribers) update();
}

function installed() {
  prompt = null;
  publish("installed");
}

export function listenForInstall() {
  if (!webHost || !mobilePlatform() || standalone()) return;
  window.addEventListener("appinstalled", installed);
  if (mobilePlatform() !== "android") return;
  window.addEventListener("beforeinstallprompt", (event) => {
    if (offer === "installed" || offer === "pending") return;
    event.preventDefault();
    prompt = event as InstallPrompt;
    publish("ready");
  });
}

export async function requestInstall() {
  if (!prompt) return;
  const request = prompt;
  prompt = null;
  publish("pending");
  try {
    await request.prompt();
    if ((await request.userChoice).outcome === "accepted") installed();
  } catch {
    // Expired prompts fall back to the browser menu.
  } finally {
    if (offer === "pending") publish("manual");
  }
}
