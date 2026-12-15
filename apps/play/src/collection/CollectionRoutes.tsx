import type { ReactElement } from "react";
import { CardsPage } from "../routes/cards/CardsPage";
import { PacksPage } from "../routes/packs/PacksPage";
import { useConnectedCards } from "./connected-cards";
import { useConnectedPacks } from "./connected-packs";

export function CardsRoute(): ReactElement {
  return <CardsPage source={useConnectedCards()} />;
}

export function PacksRoute(): ReactElement {
  return <PacksPage source={useConnectedPacks()} />;
}
