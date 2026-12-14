import { useEffect, useRef, useState } from "react";
import { ActionMenu, Divider, Tooltip } from "@spellwake/ui";
import {
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Eye,
  Pause,
  Play,
  RotateCcw,
  SkipBack,
  SkipForward,
} from "@spellwake/ui/icons";
import type { ViewingSource } from "./WatchGame";
import * as s from "./replay.css";

const SPEEDS = [0.5, 1, 2, 4];
const STEP_MS = 1100;

export function ReplayTransport({
  source,
  playing,
  setPlaying,
  blocked,
}: {
  source: ViewingSource;
  playing: boolean;
  setPlaying: (playing: boolean) => void;
  blocked: boolean;
}) {
  const { step, steps, go, turnStarts = [], framePending } = source;
  const [speed, setSpeed] = useState(1);
  const last = Math.max(0, steps - 1);
  const ended = step >= last;
  const [hovered, setHovered] = useState<number | null>(null);
  // The API callbacks can be replaced by an unrelated render. Only reset the clock on a new frame.
  const advance = useRef(go);
  useEffect(() => {
    advance.current = go;
  }, [go]);
  useEffect(() => {
    if (!playing) return;
    if (blocked || ended || source.notice) {
      setPlaying(false);
      return;
    }
    if (framePending) return;
    const timer = window.setTimeout(
      () => advance.current(step + 1),
      STEP_MS / speed,
    );
    return () => window.clearTimeout(timer);
  }, [
    playing,
    blocked,
    step,
    speed,
    ended,
    framePending,
    source.notice,
    setPlaying,
  ]);
  const move = (action: () => void) => {
    setPlaying(false);
    action();
  };
  const position = (value: number) => (value / Math.max(last, 1)) * 100 + "%";
  const describe = (value: number) => {
    const turn = turnStarts.findLastIndex((start) => start <= value) + 1;
    return (
      (turn ? "Turn " + turn + " · " : "") +
      "Action " +
      (value + 1) +
      " of " +
      steps
    );
  };
  const PlayIcon = playing ? Pause : ended ? RotateCcw : Play;
  const label = playing ? "Pause" : ended ? "Restart" : "Play";
  return (
    <>
      <Divider orientation="vertical" className={s.separator} />
      <div className={s.transport}>
        <button
          type="button"
          className={s.control}
          aria-label="Previous turn"
          title="Previous turn"
          disabled={!step}
          onClick={() => move(source.previousTurn)}
        >
          <SkipBack size={19} />
        </button>
        <button
          type="button"
          className={s.control}
          aria-label="Previous step"
          title="Previous action"
          disabled={!step}
          onClick={() => move(() => go(step - 1))}
        >
          <ChevronLeft size={17} />
        </button>
        <button
          type="button"
          aria-label={label}
          title={label}
          className={s.play}
          disabled={!last || blocked}
          onClick={() => {
            if (ended) go(0);
            setPlaying(!playing);
          }}
        >
          <PlayIcon size={21} />
        </button>
        <button
          type="button"
          className={s.control}
          aria-label="Next step"
          title="Next action"
          disabled={ended}
          onClick={() => move(() => go(step + 1))}
        >
          <ChevronRight size={17} />
        </button>
        <button
          type="button"
          className={s.control}
          aria-label="Next turn"
          title="Next turn"
          disabled={ended}
          onClick={() => move(source.nextTurn)}
        >
          <SkipForward size={19} />
        </button>
      </div>
      <div className={s.rail}>
        <div className={s.line}>
          <div className={s.progress} style={{ width: position(step) }} />
        </div>
        {turnStarts.map(
          (start, i) =>
            start > 0 &&
            start < last && (
              <span
                key={i}
                className={s.marker}
                data-past={step >= start}
                style={{ left: position(start) }}
              />
            ),
        )}
        <span className={s.thumb} style={{ left: position(step) }} />
        <input
          className={s.seek}
          type="range"
          min={0}
          max={last}
          disabled={!last}
          value={step}
          aria-label="Replay position"
          aria-valuetext={describe(step)}
          onPointerMove={(event) => {
            const rect = event.currentTarget.getBoundingClientRect();
            setHovered(
              Math.round(
                last *
                  Math.max(
                    0,
                    Math.min(1, (event.clientX - rect.left) / rect.width),
                  ),
              ),
            );
          }}
          onPointerLeave={() => setHovered(null)}
          onChange={(e) => move(() => go(e.currentTarget.valueAsNumber))}
        />
        <span
          aria-hidden
          className={s.tip}
          style={{ left: position(hovered ?? step) }}
        >
          {describe(hovered ?? step)}
        </span>
      </div>
      <ActionMenu
        label="Playback speed"
        commands={SPEEDS.map((n) => ({
          id: String(n),
          label: n + "×",
          current: n === speed,
        }))}
        trigger={
          <button
            className={s.speed}
            type="button"
            aria-label={"Playback speed, " + speed + "×"}
          >
            {speed}×<ChevronDown size={12} />
          </button>
        }
        onCommand={(value) => setSpeed(Number(value))}
      />
      {source.everyHand !== null && (
        <>
          <Divider orientation="vertical" className={s.separator} />
          <Tooltip
            className={s.visibility}
            aria-label="Full information"
            aria-pressed={source.everyHand}
            text={
              source.everyHand
                ? "Full information · Switch to player perspective"
                : "Player perspective · Show all hands and libraries"
            }
            onClick={() => source.setEveryHand(!source.everyHand)}
          >
            <Eye size={22} aria-hidden />
          </Tooltip>
        </>
      )}
    </>
  );
}
