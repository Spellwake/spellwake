const preference = "spellwake.site.sound";

function remember(on: boolean) {
  try {
    localStorage.setItem(preference, on ? "on" : "off");
  } catch {
    // The button still works for this visit when storage is unavailable.
  }
}

/** The landing page has its own opt-in, independent of the player's game settings. */
export function ambience(theme: HTMLAudioElement, onChange: (enabled: boolean) => void) {
  let enabled = false;
  let held = document.hidden;
  let generation = 0;
  theme.volume = 0.24;

  function pause() {
    generation++;
    theme.pause();
  }

  async function play() {
    if (held || !enabled) return;
    const attempt = ++generation;
    try {
      if (!theme.hasAttribute("src")) theme.src = theme.dataset.src!;
      await theme.play();
      if (attempt === generation) onChange(true);
    } catch {
      // Blocked autoplay leaves the preference intact and the speaker ready for a click.
      if (attempt !== generation) return;
      enabled = false;
      onChange(false);
    }
  }

  return {
    restore() {
      try {
        enabled = localStorage.getItem(preference) === "on";
      } catch {
        return;
      }
      void play();
    },
    toggle() {
      enabled = !enabled;
      remember(enabled);
      onChange(enabled);
      if (enabled) void play();
      else pause();
    },
    hold(value: boolean) {
      if (value === held) return;
      held = value;
      if (held) pause();
      else void play();
    },
    close() {
      enabled = false;
      pause();
    },
  };
}
