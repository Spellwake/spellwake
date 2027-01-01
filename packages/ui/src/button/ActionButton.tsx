import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";
import { LoaderCircle } from "../icons";
import { trackPointerLight } from "../pointer-light";
import * as s from "../controls.css";

export type PendingPlacement = "start" | "end" | "center";

export interface ActionButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  ref?: Ref<HTMLButtonElement>;
  icon?: ReactNode;
  emphasis?: "neutral" | "primary";
  treatment?: "toolbar" | "header" | "form" | "compact-form";
  pending?: boolean;
  loading?: boolean;
  pendingIndicator?: "ring" | "dots";
  pendingPlacement?: PendingPlacement;
  loadingPlacement?: PendingPlacement;
}

export function ActionButton({
  children,
  icon,
  emphasis = "neutral",
  treatment = "toolbar",
  pending = false,
  loading = false,
  pendingIndicator = "ring",
  pendingPlacement,
  loadingPlacement,
  disabled,
  type = "button",
  className,
  ...props
}: ActionButtonProps) {
  const isPending = Boolean(pending || loading);
  const placement: PendingPlacement =
    loadingPlacement ?? pendingPlacement ?? "center";
  const classes = [
    s.button,
    emphasis === "primary" && s.emphasis,
    treatment === "header" && s.headerButton,
    (treatment === "form" || treatment === "compact-form") &&
      (emphasis === "neutral" ? s.formButton : s.formPrimary),
    treatment === "compact-form" && s.compactFormButton,
    className,
  ];
  const { onPointerMove, ...buttonProps } = props;
  const spinnerNode =
    pendingIndicator === "dots" ? (
      <svg viewBox="0 0 24 24" className={s.spinner} focusable="false">
        <circle
          cx="12"
          cy="12"
          r="9"
          fill="none"
          stroke="currentColor"
          strokeWidth="3"
          strokeLinecap="round"
          strokeDasharray=".7 4.44"
        />
      </svg>
    ) : (
      <LoaderCircle className={s.spinner} />
    );

  return (
    <button
      data-ui-sound="select"
      {...buttonProps}
      type={type}
      disabled={disabled || isPending}
      aria-busy={isPending || props["aria-busy"]}
      className={classes.filter(Boolean).join(" ")}
      onPointerMove={(event) => {
        trackPointerLight(event);
        onPointerMove?.(event);
      }}
    >
      {isPending && placement === "center" ? (
        <>
          <span aria-hidden="true" className={s.buttonContentHidden}>
            {icon && <span className={s.icon}>{icon}</span>}
            {children}
          </span>
          <span aria-hidden="true" className={s.buttonCenterSpinner}>
            {spinnerNode}
          </span>
        </>
      ) : (
        <>
          {((isPending && placement === "start") || icon) && (
            <span aria-hidden="true" className={s.icon}>
              {isPending && placement === "start" ? spinnerNode : icon}
            </span>
          )}
          {children}
          {isPending && placement === "end" && (
            <span aria-hidden="true" className={s.icon}>
              {spinnerNode}
            </span>
          )}
        </>
      )}
    </button>
  );
}
