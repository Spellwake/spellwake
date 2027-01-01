import { useId, useSyncExternalStore } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { Dialog } from "@spellwake/ui";
import { readOffer, requestInstall, watchOffer } from "./install-offer";
import { InstallSteps } from "./InstallSteps";
import { mobilePlatform, standalone, webHost } from "./runtime";
import * as u from "../components/utility-dialog.css";
import * as s from "./mobile-install.css";

export function useMobileInstall() {
  const offer = useSyncExternalStore(watchOffer, readOffer, readOffer);
  const id = useId();
  const location = useLocation();
  const navigate = useNavigate();
  const platform = webHost && typeof window !== "undefined" && !standalone() && mobilePlatform();
  if (!platform || offer === "installed") return null;
  return {
    open() {
      if (offer === "ready") void requestInstall();
      // Put the drawer in history so Android Back and iOS edge swipes dismiss
      // it without losing form input or putting install details in a shared URL.
      if (offer === "manual" && location.state?.installDrawer !== id) {
        const { pathname, search, hash } = location;
        void navigate(
          { pathname, search, hash },
          {
            state: { ...location.state, installDrawer: id },
            preventScrollReset: true,
          },
        );
      }
    },
    instructions: (
      <Dialog
        open={location.state?.installDrawer === id}
        title="Install Spellwake"
        size="compact"
        className={u.shell}
        titleBadge={
          <span className={u.titleEyebrow}>
            {platform === "iphone" ? "iPhone and iPad" : "Android"}
          </span>
        }
        onClose={() => void navigate(-1)}
      >
        <div className={s.steps}>
          <InstallSteps platform={platform} onApp />
        </div>
      </Dialog>
    ),
  };
}
