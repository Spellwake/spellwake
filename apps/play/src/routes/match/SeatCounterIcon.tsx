import type { ReactElement } from "react";
import {
  Bolt,
  CircleDot,
  Crown,
  Gauge,
  Hourglass,
  Skull,
  Sparkles,
  Sun,
  Ticket,
} from "@spellwake/ui/icons";
import { CardIcon } from "../../components/CardIcon";
import type { DisplaySeatCounter } from "../../match/seat-counters";
import { CommanderDamageIcon } from "./CommanderDamageIcon";

/** Canonical icon mapping shared 1:1 between MatchSeatBar and BoardSeatCrest. */
export function SeatCounterIcon({
  counter,
  size = 14,
  strokeWidth,
}: {
  counter: DisplaySeatCounter;
  size?: number;
  strokeWidth?: number;
}): ReactElement {
  const iconProps = strokeWidth
    ? { size, strokeWidth, "aria-hidden": true as const }
    : { size, "aria-hidden": true as const };
  switch (counter.key) {
    case "monarch":
      return <Crown {...iconProps} />;
    case "city-blessing":
      return <Sun {...iconProps} />;
    case "speed":
      return <Gauge {...iconProps} />;
    case "phased-out":
      return <Hourglass {...iconProps} />;
  }
  switch (counter.tone) {
    case "poison":
      return <Skull {...iconProps} />;
    case "experience":
      return <Sparkles {...iconProps} />;
    case "energy":
      return <Bolt {...iconProps} />;
    case "rad":
      return <CardIcon name="rad" size={size} />;
    case "commander":
    case "commander-danger":
      return <CommanderDamageIcon direction={counter.direction} size={size} />;
    default:
      if (counter.key.includes("ticket")) {
        return <Ticket {...iconProps} />;
      }
      return <CircleDot {...iconProps} />;
  }
}
