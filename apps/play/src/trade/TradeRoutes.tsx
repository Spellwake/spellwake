import { useCallback, type ReactElement } from "react";
import { useLocation, useNavigate, useParams } from "react-router-dom";
import { identifierSchema } from "@spellwake/application-contracts";
import { useConnectedMessaging } from "../messaging/connected-messaging";
import { TradePage } from "../routes/trade/TradePage";
import { useConnectedTrade } from "./connected-trade";

/** Where Back and Done go when the room was opened directly, not from another surface. */
const FALLBACK = "/collection/decks";

/** The surface that opened the room, such as a Messages thread over Decks. */
function useOrigin(): string {
  const location = useLocation();
  const state: unknown = location.state;
  return state &&
    typeof state === "object" &&
    "from" in state &&
    typeof state.from === "string" &&
    state.from.startsWith("/")
    ? state.from
    : FALLBACK;
}

function AccountTrade({ partnerId }: { partnerId: string }): ReactElement {
  const navigate = useNavigate();
  const origin = useOrigin();
  const leave = useCallback(() => void navigate(origin), [navigate, origin]);
  const trade = useConnectedTrade(partnerId);
  const messaging = useConnectedMessaging(
    identifierSchema.safeParse(partnerId).success ? partnerId : null,
  );
  return (
    <TradePage
      source={trade}
      messaging={messaging}
      onBack={leave}
      onFinish={leave}
    />
  );
}

/** The trade room with one person. Leaving keeps the room; only Cancel trade closes it. */
export function TradeRoute(): ReactElement {
  const { personId = "" } = useParams();
  return <AccountTrade key={personId} partnerId={personId} />;
}
