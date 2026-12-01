import type { ReactElement } from "react";
import {
  Toaster as SonnerToaster,
  toast,
  type ToasterProps,
} from "sonner";
import * as s from "./toaster.css";

export { toast };
export type SpellwakeToasterProps = Omit<ToasterProps, "theme" | "toastOptions">;

/**
 * Spellwake's standardized toast host built on Sonner with frosted
 * smoked-obsidian glass styling, dynamic stacking, and swipe-to-dismiss.
 * Mount once at the application root.
 */
export function Toaster(props: SpellwakeToasterProps): ReactElement {
  return (
    <SonnerToaster
      theme="dark"
      position="bottom-right"
      gap={10}
      duration={4200}
      closeButton
      className={s.toaster}
      toastOptions={{
        unstyled: true,
        classNames: {
          toast: s.toast,
          title: s.title,
          description: s.description,
          success: s.success,
          warning: s.warning,
          error: s.error,
          closeButton: s.closeButton,
        },
      }}
      {...props}
    />
  );
}
