import { Component, type ReactElement, type ReactNode } from "react";
import { toast } from "@spellwake/ui";

type Props = {
  children: ReactNode;
  onClose?: () => void;
  label?: string;
  /** Resets an error state when the active overlay view changes without remounting children. */
  resetKey?: string | number | null;
};

type State = {
  failed: boolean;
  prevResetKey: string | number | null | undefined;
};

/**
 * Isolates transient lazy-chunk or CSS preload failures inside modal and drawer
 * overlays so an active match, lobby, or builder screen underneath never crashes.
 */
export class OverlayErrorBoundary extends Component<Props, State> {
  override state: State = {
    failed: false,
    prevResetKey: this.props.resetKey,
  };

  static getDerivedStateFromProps(
    props: Props,
    state: State,
  ): Partial<State> | null {
    if (props.resetKey !== state.prevResetKey) {
      return { failed: false, prevResetKey: props.resetKey };
    }
    return null;
  }

  static getDerivedStateFromError(): Partial<State> {
    return { failed: true };
  }

  override componentDidCatch(error: unknown): void {
    console.error("Overlay chunk or render error", error);
    const label = this.props.label ?? "panel";
    toast.error(`Couldn’t load ${label}. Try again.`, {
      id: `overlay-error-${label}`,
    });
    this.props.onClose?.();
  }

  override render(): ReactNode {
    if (this.state.failed) return null;
    return this.props.children as ReactElement;
  }
}
