import { useEffect, useState } from "react";
import { useActiveSession } from "../../data/active-session";
import { desktopUpdater } from "../../play/desktop-update";
import {
  hasTournamentSeat,
  type UpdateNotice,
} from "../../play/match-admission";
import { standalone, webHost } from "../../pwa/runtime";
import { DesktopUpdates } from "./DesktopUpdates";
import { UpdateDialog } from "./UpdateDialog";
import * as s from "./update-dialog.css";

/** Unlike an admission block, losing connectivity should never take focus. */
function OfflineStatus() {
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    let timer: number;
    const online = () => {
      window.clearTimeout(timer);
      setVisible(false);
    };
    const offline = () => {
      window.clearTimeout(timer);
      setVisible(true);
      timer = window.setTimeout(online, 6000);
    };
    window.addEventListener("offline", offline);
    window.addEventListener("online", online);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("offline", offline);
      window.removeEventListener("online", online);
    };
  }, []);
  return visible ? (
    <div className={s.offline} role="status">
      You’re offline. Reconnect to save changes.
    </div>
  ) : null;
}

// Mount outside the phone drawer provider so updates stay centered on every device.
export function UpdateNotices({
  browsing,
  immersive,
}: {
  browsing: boolean;
  immersive: boolean;
}) {
  const [notice, setNotice] = useState<UpdateNotice | null>(null);
  const blocked =
    notice === "ready" ||
    notice === "downloading" ||
    notice === "desktop-required" ||
    notice === "manual-required" ||
    notice === "web-required";
  const session = useActiveSession(blocked && !immersive, true).data;
  const playing = immersive || !!session?.activeMatch;
  useEffect(() => {
    if (playing) {
      setNotice(null);
      return;
    }
    const show = (event: CustomEvent<UpdateNotice>) => setNotice(event.detail);
    window.addEventListener("spellwake:update-needed", show);
    return () => window.removeEventListener("spellwake:update-needed", show);
  }, [playing]);
  return (
    <>
      {desktopUpdater && (
        <DesktopUpdates
          updater={desktopUpdater}
          browsing={browsing && !playing}
          notice={notice}
        />
      )}
      {!playing && notice && (
        <UpdateDialog
          notice={
            blocked && hasTournamentSeat(session?.activeSyncEvent)
              ? "tournament-active"
              : notice
          }
          onDismiss={() => setNotice(null)}
        />
      )}
      {!immersive && webHost && standalone() && <OfflineStatus />}
    </>
  );
}
