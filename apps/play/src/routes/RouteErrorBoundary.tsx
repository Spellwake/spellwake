import type { ReactElement } from "react";
import {
  isRouteErrorResponse,
  useNavigate,
  useRouteError,
} from "react-router-dom";
import { ActionButton, EmptyState } from "@spellwake/ui";
import { RefreshCw } from "@spellwake/ui/icons";

/**
 * Root React Router error boundary so uncaught render or route errors present
 * a clean Spellwake recovery surface instead of React Router's raw fallback.
 */
export function RouteErrorBoundary(): ReactElement {
  const error = useRouteError();
  const navigate = useNavigate();

  let title = "Something went wrong";
  let detail: string | null = null;

  if (isRouteErrorResponse(error)) {
    title = error.status === 404 ? "Page not found" : `Error ${error.status}`;
    detail = error.statusText || null;
  } else if (error instanceof Error && import.meta.env.DEV) {
    detail = error.message;
  }

  return (
    <main
      style={{
        minHeight: "100dvh",
        display: "grid",
        gridTemplateRows: "2fr auto 3fr",
        justifyItems: "center",
        alignItems: "center",
        padding: "32px 20px",
        background: "#090d14",
        color: "#e6ecf5",
      }}
    >
      <div style={{ gridRow: 2, maxWidth: "460px", width: "100%" }}>
        <EmptyState
          title={title}
          {...(detail ? { body: detail } : {})}
          action={
            <div
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                gap: "10px",
                flexWrap: "wrap",
              }}
            >
              <ActionButton
                treatment="compact-form"
                emphasis="primary"
                icon={<RefreshCw />}
                onClick={() => window.location.reload()}
              >
                Reload
              </ActionButton>
              <ActionButton
                treatment="compact-form"
                onClick={() => void navigate("/collection/decks", { replace: true })}
              >
                Go home
              </ActionButton>
            </div>
          }
        />
      </div>
    </main>
  );
}
