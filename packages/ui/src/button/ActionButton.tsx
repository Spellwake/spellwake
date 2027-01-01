import { useContext, type ButtonHTMLAttributes, type ReactNode, type Ref } from "react";
import { LoaderCircle } from "../icons";
import { trackPointerLight } from "../pointer-light";
import {
  DefaultButtonEmphasisContext,
  type ButtonEmphasis,
} from "./button-emphasis-context";
import * as s from "../controls.css";

export type PendingPlacement = "start" | "end" | "center";
export type { ButtonEmphasis };

export interface ActionButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  ref?: Ref<HTMLButtonElement>;
  icon?: ReactNode;
  emphasis?: ButtonEmphasis;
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
  emphasis,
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
  const defaultEmphasis = useContext(DefaultButtonEmphasisContext);
  const resolvedEmphasis = emphasis ?? defaultEmphasis;
  const isPrimary = resolvedEmphasis === "primary";
  const isTertiary = resolvedEmphasis === "tertiary";
  const isPending = Boolean(pending || loading);
  const placement: PendingPlacement =
    loadingPlacement ?? pendingPlacement ?? "center";
  const classes = [
    isTertiary ? s.tertiaryButton : s.button,
    isPrimary && s.emphasis,
    treatment === "header" && s.headerButton,
    (treatment === "form" || treatment === "compact-form") &&
      (isPrimary ? s.formPrimary : s.formButton),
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
        if (!isTertiary) trackPointerLight(event);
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
