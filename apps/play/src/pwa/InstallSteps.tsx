import {
  ArrowUpFromBracket,
  CircleCheck,
  Download,
  EllipsisVertical,
  SquarePlus,
} from "../../../../packages/ui/src/icons.tsx";

/** Shared by the website, the lightweight install page and the in-app drawer. */
export function InstallSteps({ platform, onApp }: { platform: "iphone" | "android"; onApp: boolean }) {
  const safari = platform === "iphone";
  const browser = safari ? "Safari" : "Chrome";
  const menu = safari ? (
    <>
      <strong>
        <ArrowUpFromBracket /> Share
      </strong>{" "}
      in the toolbar or menu
    </>
  ) : (
    <strong className="install-menu">
      <EllipsisVertical /> More
    </strong>
  );
  const action = safari ? (
    <strong>
      <SquarePlus /> Add to Home Screen
    </strong>
  ) : (
    <>
      <strong>
        <Download /> Install and create shortcut
      </strong>{" "}
      or{" "}
      <strong>
        <SquarePlus /> Add to Home screen
      </strong>
    </>
  );
  return (
    <ol>
      {onApp ? (
        <>
          <li>
            In {browser}, tap {menu}.
          </li>
          <li>Choose {action}.</li>
        </>
      ) : (
        <>
          <li>
            Open{" "}
            <a
              href={`https://app.spellwake.com/install/?device=${platform}`}
              target="_blank"
              rel="noopener noreferrer"
            >
              app.spellwake.com
            </a>{" "}
            in {browser}.
          </li>
          <li>
            Tap {menu}, then {action}.
          </li>
        </>
      )}
      <li>
        {safari ? (
          <>
            Enable <strong>Open as Web App</strong> if shown, then tap <strong>Add</strong>.
          </>
        ) : (
          <>
            Choose{" "}
            <strong>
              <CircleCheck /> Install
            </strong>{" "}
            and confirm.
          </>
        )}
      </li>
    </ol>
  );
}
