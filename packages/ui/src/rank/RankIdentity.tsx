import type { ReactNode } from "react";
import { motion } from "motion/react";
import { controlMotion } from "../control-motion";
import { useAllowsControlMotion } from "../useAllowsControlMotion";
import * as s from "./rank.css";

export type RankIdentityProps = {
  tier: string;
  presentation: "season" | "standings" | "profile";
  ratingLabel?: string;
} & (
  | { emblemSrc: string; emblem?: never }
  | { emblem: ReactNode; emblemSrc?: never }
);

/** Read-only tier identity. Tables with a separate rating column omit ratingLabel. */
export function RankIdentity({
  tier,
  emblem,
  emblemSrc,
  presentation,
  ratingLabel,
}: RankIdentityProps) {
  const animate = useAllowsControlMotion();
  return (
    <div className={s.identity} data-presentation={presentation}>
      <motion.span
        key={tier}
        aria-hidden
        className={s.emblem}
        initial={animate ? { opacity: 0, scale: 0.96 } : false}
        animate={{ opacity: 1, scale: 1 }}
        transition={{
          duration: animate ? controlMotion.settle : 0,
          ease: controlMotion.ease,
        }}
      >
        {emblemSrc !== undefined ? <img src={emblemSrc} alt="" /> : emblem}
      </motion.span>
      <span className={s.copy}>
        <span className={s.tier}>{tier}</span>
        {ratingLabel && <span className={s.rating}>{ratingLabel}</span>}
      </span>
    </div>
  );
}
