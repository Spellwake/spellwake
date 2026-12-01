import type { ReactElement } from "react";
import { ListingsPage } from "../routes/market/ListingsPage";
import { MyMarketPage } from "../routes/market/MyMarketPage";
import { SupplyPage } from "../routes/market/SupplyPage";
import { PredictionsPage } from "../routes/market/PredictionsPage";
import { useConnectedPredictions } from "./connected-predictions";
import { useConnectedListings } from "./connected-listings";
import { useConnectedSupply } from "./connected-supply";

/** Market Listings, backed by the application API. */
export function ListingsRoute(): ReactElement {
  return <ListingsPage source={useConnectedListings()} />;
}

/** Market Supply, backed by the application API. */
export function SupplyRoute(): ReactElement {
  return <SupplyPage source={useConnectedSupply()} />;
}

/** Market Predictions, backed by the application API. */
export function PredictionsRoute(): ReactElement {
  return <PredictionsPage source={useConnectedPredictions()} />;
}

/** Market -> My market: active listings, open buy orders, and predictions in one hub. */
export function MyMarketRoute(): ReactElement {
  return (
    <MyMarketPage
      listingsSource={useConnectedListings()}
      predictionsSource={useConnectedPredictions()}
    />
  );
}
