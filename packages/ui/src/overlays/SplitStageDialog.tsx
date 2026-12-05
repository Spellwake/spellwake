import {
  useEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import { Dialog } from "./Dialog";
import * as s from "./splitStageDialog.css";

export interface SplitStageBackdropProps {
  /** Optional artwork URL rendered softly blurred behind the preview subject. */
  artUrl?: string | null;
}

/**
 * Card backdrops must always use the card's artwork crop (`art_crop`), never
 * the full card frame (`normal`, `large`, `small`, `png`, `border_crop`).
 */
function normalizeBackdropArtUrl(url: string | null | undefined): string | null {
  if (!url) return null;
  return url.replace(
    /^(https:\/\/cards\.scryfall\.io\/)(?:normal|large|small|png|border_crop)(\/)/i,
    "$1art_crop$2",
  );
}

/**
 * Shared atmospheric artwork backdrop + obsidian vignette for the left preview
 * chamber of every Split Stage dialog. Falls back cleanly to the chamber's
 * deep obsidian radial surface when `artUrl` is absent.
 */
export function SplitStageBackdrop({
  artUrl,
}: SplitStageBackdropProps): ReactElement {
  const resolvedArtUrl = normalizeBackdropArtUrl(artUrl);
  const [currentUrl, setCurrentUrl] = useState<string | null>(resolvedArtUrl);
  const [prevUrl, setPrevUrl] = useState<string | null>(null);
  const [incomingVisible, setIncomingVisible] = useState(true);
  const currentRef = useRef<string | null>(resolvedArtUrl);

  useEffect(() => {
    if (resolvedArtUrl === currentRef.current) return;
    let isCancelled = false;
    let raf1: number | null = null;
    let raf2: number | null = null;
    let clearTimer: number | null = null;

    const commitSwap = (): void => {
      if (isCancelled) return;
      const oldUrl = currentRef.current;
      currentRef.current = resolvedArtUrl;

      const prefersReduced =
        typeof window !== "undefined" &&
        window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      if (prefersReduced || !oldUrl) {
        setPrevUrl(null);
        setCurrentUrl(resolvedArtUrl);
        setIncomingVisible(true);
        return;
      }

      setPrevUrl(oldUrl);
      setCurrentUrl(resolvedArtUrl);
      setIncomingVisible(false);

      raf1 = window.requestAnimationFrame(() => {
        raf2 = window.requestAnimationFrame(() => {
          setIncomingVisible(true);
        });
      });
      clearTimer = window.setTimeout(() => {
        setPrevUrl(null);
      }, 320);
    };

    if (!resolvedArtUrl) {
      commitSwap();
    } else {
      const loader = new Image();
      loader.crossOrigin = "anonymous";
      const finalize = async (): Promise<void> => {
        if (typeof loader.decode === "function") {
          await loader.decode().catch(() => undefined);
        }
        commitSwap();
      };
      loader.onload = () => {
        void finalize();
      };
      loader.onerror = () => {
        commitSwap();
      };
      loader.src = resolvedArtUrl;
      if (loader.complete && loader.naturalWidth > 0) {
        loader.onload = null;
        void finalize();
      }
    }

    return () => {
      isCancelled = true;
      if (raf1 !== null) window.cancelAnimationFrame(raf1);
      if (raf2 !== null) window.cancelAnimationFrame(raf2);
      if (clearTimer !== null) window.clearTimeout(clearTimer);
    };
  }, [resolvedArtUrl]);

  return (
    <div className={s.backdrop} aria-hidden="true">
      {prevUrl && (
        <img
          key={`prev:${prevUrl}`}
          className={s.backdropImage}
          src={prevUrl}
          crossOrigin="anonymous"
          alt=""
          draggable={false}
          style={{
            opacity: incomingVisible ? 0 : undefined,
            transition: "opacity 280ms cubic-bezier(0.22, 1, 0.36, 1)",
          }}
        />
      )}
      {currentUrl && (
        <img
          key={`curr:${currentUrl}`}
          className={s.backdropImage}
          src={currentUrl}
          crossOrigin="anonymous"
          alt=""
          draggable={false}
          style={{
            opacity: incomingVisible ? undefined : 0,
            transition: "opacity 280ms cubic-bezier(0.22, 1, 0.36, 1)",
          }}
        />
      )}
      <span className={s.backdropVignette} />
    </div>
  );
}

export interface SplitStageDialogProps {
  open: boolean;
  /** Accessible dialog title (announced to screen readers). */
  title: string;
  onClose: () => void;
  busy?: boolean;
  /** Hide the top-right floating X when the controls pane provides its own Cancel link. */
  showCloseButton?: boolean;
  returnFocusRef?: RefObject<HTMLElement | null>;
  /** Optional artwork URL blurred behind the left showcase subject. */
  backdropArtUrl?: string | null;
  /** Optional badge pinned in the top-right corner of the left showcase chamber (e.g., Foil pill). */
  showcaseBadge?: ReactNode;
  /** Visual subject centered inside the darker left showcase chamber. */
  showcase: ReactNode;
  /** Controls, ledger, and actions rendered in the lighter right pane. */
  children: ReactNode;
  className?: string;
}

/**
 * Shared Two-Tone Split Stage dialog primitive: darker charcoal-gray showcase
 * chamber on the left (#10131a) with ambient artwork backdrop and lighter
 * smoked-obsidian controls pane on the right (#191d27), locked to a consistent
 * desktop footprint so multi-step flows never shift dimensions.
 */
export function SplitStageDialog({
  open,
  title,
  onClose,
  busy = false,
  showCloseButton = true,
  returnFocusRef,
  backdropArtUrl,
  showcaseBadge,
  showcase,
  children,
  className,
}: SplitStageDialogProps): ReactElement {
  const classes = [s.dialog, className ?? ""].filter(Boolean).join(" ");

  return (
    <Dialog
      open={open}
      title={title}
      chrome="bare"
      showCloseButton={showCloseButton}
      className={classes}
      busy={busy}
      {...(returnFocusRef ? { returnFocusRef } : {})}
      onClose={onClose}
    >
      <div className={s.grid}>
        <div className={s.showcase}>
          <SplitStageBackdrop artUrl={backdropArtUrl ?? null} />
          <span className={s.glow} aria-hidden="true" />
          {showcaseBadge && <div className={s.badge}>{showcaseBadge}</div>}
          <div className={s.stageContent}>{showcase}</div>
        </div>
        <div className={s.controls}>{children}</div>
      </div>
    </Dialog>
  );
}
