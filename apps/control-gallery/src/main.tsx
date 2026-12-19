import { lazy, Suspense } from "react";
import { createRoot } from "react-dom/client";

const GalleryApp = lazy(() => import("./GalleryApp"));

createRoot(document.getElementById("root")!).render(
  <Suspense fallback={null}>
    <GalleryApp />
  </Suspense>,
);
