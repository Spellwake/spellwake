import { useEffect, type ReactElement } from "react";
import {
  isRouteErrorResponse,
  useNavigate,
  useRouteError,
} from "react-router-dom";
import { ActionButton, EmptyState } from "@spellwake/ui";

/**
 * Root React Router error boundary so uncaught render or route errors present
 * a clean Spellwake recovery surface instead of React Router's raw fallback.
 */
export function RouteErrorBoundary(): ReactElement {
  const error = useRouteError();
  const navigate = useNavigate();

  useEffect(() => {
    // A new deployment can retire an old chunk. React.lazy caches its
    // rejection. Only refresh for that case, once per route per minute.
    if (!(error instanceof Error) ||
        !/loading chunk|dynamically imported module|importing a module script|preload css/i.test(error.message)) return;
    const restore = () => {
      if (!navigator.onLine) return;
      try {
        const key = "spellwake.chunk-recovery";
        const last = JSON.parse(sessionStorage.getItem(key) ?? "null");
        if (last?.path === location.pathname && Date.now() - last.time < 60_000) return;
        sessionStorage.setItem(key, JSON.stringify({ path: location.pathname, time: Date.now() }));
        location.reload();
      } catch {
        // Storage is required for the reload guard.
      }
    };
    window.addEventListener("online", restore);
    restore();
    return () => window.removeEventListener("online", restore);
  }, [error]);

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
