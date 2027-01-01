import { useEffect, useRef, useState, type ReactElement } from "react";
import {
  DeckBoxStill,
  mountBoxMotion,
  type BoxAppearance,
  type BoxMotion,
} from "@spellwake/deck-box";
import { DECK_BOX_MODEL_URL } from "../../lib/deck-box-model";
import * as s from "./play-dialog.css";

type PlayDeckBoxProps = {
  appearance: BoxAppearance;
  /** Settles back to the closed, front-facing still before the ranked handoff. */
  resting: boolean;
};

/**
 * The selected deck's box, free to turn. The cached still paints first and stays
 * mounted underneath: it covers the 3D load, stands in when WebGL is unavailable,
 * and is the element the ranked search measures its flight from.
 */
export function PlayDeckBox(props: PlayDeckBoxProps): ReactElement {
  // A refetch can hand over an equal appearance as a new object. Only an actual
  // change may replace the surface and the angle the player turned it to.
  return <MountedPlayDeckBox key={JSON.stringify(props.appearance)} {...props} />;
}

function MountedPlayDeckBox({
  appearance,
  resting,
}: PlayDeckBoxProps): ReactElement {
  const host = useRef<HTMLDivElement>(null);
  const [live, setLive] = useState(false);

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const request = new AbortController();
    let box: BoxMotion | undefined;
    void mountBoxMotion(element, DECK_BOX_MODEL_URL, {
      artworkUrl: import.meta.env.BASE_URL,
      collection: false,
      showcase: true,
      appearance,
      signal: request.signal,
      onDraw: () => {
        if (!request.signal.aborted) setLive(true);
      },
    }).then(
      (mounted) => {
        if (request.signal.aborted) mounted.dispose();
        else box = mounted;
      },
      (error: unknown) => {
        // The still remains in place, so the dialog loses only the rotation.
        if (!request.signal.aborted)
          console.error("Unable to load the interactive deck box.", error);
      },
    );
    return () => {
      request.abort();
      box?.dispose();
    };
    // The key above remounts this component whenever the appearance changes.
  }, []);

  return (
    <div className={s.boxStage} data-live={live && !resting}>
      <DeckBoxStill
        className={s.boxStill}
        appearance={appearance}
        modelUrl={DECK_BOX_MODEL_URL}
        artworkUrl={import.meta.env.BASE_URL}
      />
      {/* A drag turns the box, so it must not also pull the phone drawer down. */}
      <div ref={host} className={s.boxLive} data-vaul-no-drag="" />
    </div>
  );
}
