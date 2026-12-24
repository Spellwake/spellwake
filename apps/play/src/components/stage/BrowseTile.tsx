import {
  useMemo,
  type ButtonHTMLAttributes,
  type ReactElement,
  type ReactNode,
} from "react";
import {
  cardTileTiltHandlers,
  type CardTileTiltOptions,
} from "../../routes/cards/card-tilt";
import * as s from "./split-stage.css";

export type BrowseTileProps = Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  "children"
> & {
  /** Whether this tile is the active desktop selection. Omit on compact layouts that open a dialog instead. */
  selected?: boolean | undefined;
  /** Visual subject inside the dark artwork frame (CardFace, SealedProductStill, etc.). */
  art: ReactNode;
  /** Optional corner badges overlaid inside the artwork frame. */
  artOverlay?: ReactNode;
  /** Text/metadata rendered below the artwork frame. */
  children?: ReactNode;
  /** Enable pointer-tracked 3D tilt + zoom on hover. Default true. */
  tilt?: boolean;
  /** Customize hover scale or tilt mode through the shared physical card tilt system. */
  tiltOptions?: CardTileTiltOptions;
  /** Optional extra class on the outer artwork box. */
  artBoxClassName?: string;
};

/**
 * Shared interactive grid tile for Collection Cards, Collection Packs, Market
 * Listings, Predictions, and Supply. Supplies the canonical smoked-glass frame,
 * hover outline, selected ivory/brass outline, and unified physical-card tilt.
 */
export function BrowseTile({
  selected,
  art,
  artOverlay,
  children,
  tilt = true,
  tiltOptions,
  className,
  artBoxClassName,
  onPointerMove,
  onPointerLeave,
  onPointerCancel,
  ...rest
}: BrowseTileProps): ReactElement {
  const tiltHandlers = useMemo(
    () => (tilt ? cardTileTiltHandlers<HTMLButtonElement>(tiltOptions) : null),
    [tilt, tiltOptions],
  );

  const buttonClass = className ? `${s.tile} ${className}` : s.tile;
  const artBoxClass = artBoxClassName
    ? `${s.tileArtBox} ${artBoxClassName}`
    : s.tileArtBox;

  return (
    <button
      type="button"
      className={buttonClass}
      {...(selected !== undefined ? { "aria-pressed": selected } : {})}
      onPointerMove={(event) => {
        tiltHandlers?.onPointerMove(event);
        onPointerMove?.(event);
      }}
      onPointerLeave={(event) => {
        tiltHandlers?.onPointerLeave(event);
        onPointerLeave?.(event);
      }}
      onPointerCancel={(event) => {
        tiltHandlers?.onPointerCancel(event);
        onPointerCancel?.(event);
      }}
      {...rest}
    >
      <span className={artBoxClass}>
        {artOverlay}
        <span className={s.tileArtInner}>{art}</span>
      </span>
      {children}
    </button>
  );
}
