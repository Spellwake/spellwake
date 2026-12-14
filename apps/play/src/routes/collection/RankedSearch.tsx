import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { DeckBoxStill } from "@spellwake/deck-box";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  portraitSealLabel,
  type PortraitSealId,
} from "@spellwake/rank-emblem/spec";
import { ActionButton, Divider } from "@spellwake/ui";
import { Portrait } from "../../account/Portrait";
import type { Portrait as PortraitData } from "../../account/account-sources";
import { OptionalGlobalUtilityCluster } from "../../components/shell/GlobalUtilityCluster";
import {
  LENGTH_LABEL,
  elapsedTime,
  waitLabel,
  type FindMatchSource,
} from "../../play/find-match";
import { useFocusTask } from "../frame-mode";
import { preloadRouteChunk } from "../route-preload";
import { moveIntoSearch, type PlayOrigin } from "./ranked-motion";
import { DECK_BOX_MODEL_URL, type PlayProps } from "./DeckShelfPage";
import * as s from "./ranked-search.css";

export type QueuePlayer = {
  portrait: PortraitData | null;
  formatRankSealId: PortraitSealId;
};

function SearchTime({
  since,
  waitEstimate,
}: Pick<FindMatchSource, "since" | "waitEstimate">) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  const seconds =
    since === null ? 0 : Math.max(0, Math.floor((now - since) / 1000));
  const value = elapsedTime(seconds);
  const estimate = waitLabel(waitEstimate, seconds);
  return (
    <>
      <div className={s.time}>
        <span
          role="timer"
          aria-label={`Time in queue ${value}`}
          className={s.digits}
        >
          {Array.from(value, (char, index) => (
            <span aria-hidden="true" key={index}>
              {char}
            </span>
          ))}
        </span>
      </div>
      <div className={s.estimate}>{estimate}</div>
    </>
  );
}

export function RankedSearch({
  motion,
  origin,
  deck,
  find,
  player,
  stopping,
  onCancel,
}: {
  motion: boolean;
  origin: PlayOrigin | undefined;
  deck: PlayProps["deck"];
  find: FindMatchSource;
  player: QueuePlayer | undefined;
  stopping: boolean;
  onCancel: () => void;
}): ReactElement {
  const focused = useFocusTask();
  const scene = useRef<HTMLElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => {
    if (!focused || !motion || !origin || !scene.current) return;
    return moveIntoSearch(scene.current, origin);
  }, [focused, motion, origin]);
  useEffect(() => {
    title.current?.focus({ preventScroll: true });
    preloadRouteChunk("/match");
  }, []);
  const seal = player?.formatRankSealId ?? DEFAULT_UNBADGED_SEAL_ID;
  const found = find.phase === "found";
  const seats = find.searchingSeatCount;
  const length = find.searchingLength;
  const details = [
    seats && seats > 2 ? `${seats}-player` : null,
    length ? LENGTH_LABEL[length] : null,
  ]
    .filter(Boolean)
    .join(" · ");
  const recovered = find.recoveredDeck;
  const activeDeck = recovered ?? (find.terms ? deck : null);
  return (
    <section
      ref={scene}
      data-motion={motion}
      className={s.scene}
      aria-label="Ranked matchmaking"
      data-found={found}
    >
      <div aria-hidden="true" className={s.sparks}>
        {Array.from({ length: 32 }, (_, i) => (
          <i
            key={i}
            style={{
              left: `${(i * 37) % 99}%`,
              top: `${16 + ((i * 23) % 70)}%`,
              animationDelay: `-${(i * 3.7) % 13}s`,
              animationDuration: `${9 + (i % 8)}s`,
            }}
          />
        ))}
      </div>
      <header className={s.header}>
        <img
          className={s.mark}
          src={`${import.meta.env.BASE_URL}logo.svg`}
          alt="Spellwake"
        />
        <Divider orientation="vertical" className={s.markDivider} />
        <div className={s.terms}>
          <h1>Ranked</h1>
          {details && <span>{details}</span>}
        </div>
        {focused && <OptionalGlobalUtilityCluster />}
      </header>
      <div className={s.center}>
        <div className={s.crest} data-search-seal="">
          <Portrait
            portrait={player?.portrait ?? null}
            sealId={seal}
            diameter={240}
            label={
              seal === DEFAULT_UNBADGED_SEAL_ID
                ? "Unranked"
                : portraitSealLabel(seal)
            }
          />
        </div>
        <h2 ref={title} tabIndex={-1} aria-live="polite" className={s.title}>
          {found
            ? "Match found"
            : seats && seats > 2
              ? `Finding ${seats - 1} opponents`
              : "Finding an opponent"}
        </h2>
        {found ? (
          <div className={s.time} role="status">
            Joining table…
          </div>
        ) : (
          <SearchTime
            since={find.since}
            waitEstimate={find.waitEstimate ?? null}
          />
        )}
        <div className={s.action}>
          {!found && (
            <ActionButton
              treatment="form"
              className={s.cancel}
              pending={stopping}
              disabled={stopping}
              onClick={onCancel}
            >
              Cancel search
            </ActionButton>
          )}
        </div>
      </div>
      <footer className={s.footer}>
        {activeDeck && (
          <>
            <DeckBoxStill
              className={s.box}
              appearance={activeDeck.appearance}
              modelUrl={DECK_BOX_MODEL_URL}
              artworkUrl={import.meta.env.BASE_URL}
            />
            <div className={s.details}>
              <span className={s.deck} title={activeDeck.name}>
                {activeDeck.name}
              </span>
              <span>{recovered?.format.name ?? deck.format}</span>
            </div>
          </>
        )}
      </footer>
    </section>
  );
}
