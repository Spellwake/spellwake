import { Component, type ReactElement, type ReactNode } from "react";
import { toast } from "@spellwake/ui";

type Props = {
  children: ReactNode;
  onClose?: () => void;
  label?: string;
};

type State = {
  failed: boolean;
};

/**
 * Isolates transient lazy-chunk or CSS preload failures inside modal and drawer
 * overlays so an active match, lobby, or builder screen underneath never crashes.
 */
export class OverlayErrorBoundary extends Component<Props, State> {
  override state: State = { failed: false };

  static getDerivedStateFromError(): State {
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
