import { useCallback, useMemo, useState, type ReactElement } from "react";
import { useLocation } from "react-router-dom";
import { ListingsPage } from "../routes/market/ListingsPage";
import { MyMarketPage } from "../routes/market/MyMarketPage";
import { SupplyPage } from "../routes/market/SupplyPage";
import { PredictionsPage } from "../routes/market/PredictionsPage";
import { useConnectedPredictions } from "./connected-predictions";
import { useConnectedListings } from "./connected-listings";
import { useConnectedSupply } from "./connected-supply";
import {
  quotePredictionBetFromBook,
  summarizePredictionBook,
  type BookDepthLevel,
} from "./prediction-book-quote";
import type {
  Prediction,
  PredictionsSource,
  ReadyPredictions,
} from "./prediction-sources";

interface DemoMarketEntry {
  prediction: Prediction;
  book: readonly BookDepthLevel[];
}

function buildDemoMarkets(): DemoMarketEntry[] {
  const entries: Array<{
    id: string;
    printingId: string;
    name: string;
    setCode: string;
    collectorNumber: string;
    faceUrl: string;
    currentUsd: string;
    targetUsd: string;
    deadline: string;
    book: readonly BookDepthLevel[];
  }> = [
    {
      id: "demo-sheoldred",
      printingId: "demo-p-sheoldred",
      name: "Sheoldred, the Apocalypse",
      setCode: "DMU",
      collectorNumber: "107",
      faceUrl:
        "https://cards.scryfall.io/normal/front/d/6/d67be074-cdd4-41d9-ac89-0a0456c4e4b2.jpg",
      currentUsd: "72.40",
      targetUsd: "85.00",
      deadline: "2027-01-31",
      book: [
        { side: "yes", limitCost: "64", quantity: "920" },
        { side: "yes", limitCost: "61", quantity: "480" },
        { side: "no", limitCost: "36", quantity: "510" },
        { side: "no", limitCost: "33", quantity: "310" },
      ],
    },
    {
      id: "demo-atraxa",
      printingId: "demo-p-atraxa",
      name: "Atraxa, Grand Unifier",
      setCode: "ONE",
      collectorNumber: "196",
      faceUrl:
        "https://cards.scryfall.io/normal/front/4/a/4a1f905f-1d55-4d02-9d24-e58070793d3f.jpg",
      currentUsd: "26.80",
      targetUsd: "32.00",
      deadline: "2027-02-15",
      book: [
        { side: "yes", limitCost: "58", quantity: "620" },
        { side: "yes", limitCost: "55", quantity: "340" },
        { side: "no", limitCost: "42", quantity: "450" },
        { side: "no", limitCost: "39", quantity: "260" },
      ],
    },
    {
      id: "demo-one-ring",
      printingId: "demo-p-one-ring",
      name: "The One Ring",
      setCode: "LTR",
      collectorNumber: "246",
      faceUrl:
        "https://cards.scryfall.io/normal/front/d/5/d5806e68-1054-458e-866d-1f2470f682b2.jpg",
      currentUsd: "94.50",
      targetUsd: "110.00",
      deadline: "2027-01-31",
      book: [
        { side: "yes", limitCost: "71", quantity: "1400" },
        { side: "yes", limitCost: "68", quantity: "750" },
        { side: "no", limitCost: "29", quantity: "560" },
        { side: "no", limitCost: "26", quantity: "330" },
      ],
    },
    {
      id: "demo-ragavan",
      printingId: "demo-p-ragavan",
      name: "Ragavan, Nimble Pilferer",
      setCode: "MH2",
      collectorNumber: "138",
      faceUrl:
        "https://cards.scryfall.io/normal/front/a/9/a9738cda-adb1-47fb-9f4c-ecd930228c4d.jpg",
      currentUsd: "46.20",
      targetUsd: "55.00",
      deadline: "2027-02-10",
      book: [
        { side: "yes", limitCost: "49", quantity: "410" },
        { side: "yes", limitCost: "46", quantity: "230" },
        { side: "no", limitCost: "51", quantity: "430" },
        { side: "no", limitCost: "48", quantity: "250" },
      ],
    },
    {
      id: "demo-bowmasters",
      printingId: "demo-p-bowmasters",
      name: "Orcish Bowmasters",
      setCode: "LTR",
      collectorNumber: "103",
      faceUrl:
        "https://cards.scryfall.io/normal/front/7/c/7c024bae-5631-4e20-ac69-df392ac9e109.jpg",
      currentUsd: "41.90",
      targetUsd: "48.00",
      deadline: "2027-01-31",
      book: [
        { side: "yes", limitCost: "62", quantity: "780" },
        { side: "yes", limitCost: "59", quantity: "400" },
        { side: "no", limitCost: "38", quantity: "490" },
        { side: "no", limitCost: "35", quantity: "250" },
      ],
    },
    {
      id: "demo-force-of-will",
      printingId: "demo-p-force-of-will",
      name: "Force of Will",
      setCode: "DMR",
      collectorNumber: "50",
      faceUrl:
        "https://cards.scryfall.io/normal/front/8/9/89f612d6-7c59-4a7b-a87d-45f789e88ba5.jpg",
      currentUsd: "78.00",
      targetUsd: "90.00",
      deadline: "2027-02-28",
      book: [
        { side: "yes", limitCost: "55", quantity: "560" },
        { side: "yes", limitCost: "52", quantity: "320" },
        { side: "no", limitCost: "45", quantity: "460" },
        { side: "no", limitCost: "42", quantity: "260" },
      ],
    },
  ];

  return entries.map((entry) => ({
    book: entry.book,
    prediction: {
      id: entry.id,
      card: {
        printingId: entry.printingId,
        name: entry.name,
        setCode: entry.setCode,
        collectorNumber: entry.collectorNumber,
        finish: "Nonfoil",
        faceUrl: entry.faceUrl,
      },
      targetUsd: entry.targetUsd,
      currentUsd: entry.currentUsd,
      bookSummary: summarizePredictionBook(entry.book),
      condition: "reached_by",
      deadline: entry.deadline,
      closesAt: "2027-01-24T00:00:00Z",
      state: "open",
      accepting: true,
      outcome: null,
      evidence: null,
      voidReason: null,
      mine: { kind: "none" },
      authored: false,
    },
  }));
}

function DemoPredictionsRoute(): ReactElement {
  const demoEntries = useMemo(() => buildDemoMarkets(), []);
  const [betTarget, setBetTarget] = useState<{
    predictionId: string;
    amount: number;
    limitCostCoins?: number | null;
  } | null>(null);

  const quoteFor = useCallback(
    (
      predictionId: string | null,
      amount: number,
      limitCostCoins?: number | null,
    ) => {
      if (!predictionId || amount <= 0) {
        setBetTarget(null);
      } else {
        setBetTarget({
          predictionId,
          amount,
          limitCostCoins: limitCostCoins ?? null,
        });
      }
    },
    [],
  );

  const quote: ReadyPredictions["quote"] = useMemo(() => {
    if (!betTarget) return null;
    const found = demoEntries.find(
      (entry) => entry.prediction.id === betTarget.predictionId,
    );
    if (!found) return null;
    const summary = summarizePredictionBook(found.book);
    const customLimit =
      betTarget.limitCostCoins != null ? betTarget.limitCostCoins : undefined;
    const yesQuote = quotePredictionBetFromBook(
      found.book,
      "yes",
      betTarget.amount,
      customLimit,
    );
    const noQuote = quotePredictionBetFromBook(
      found.book,
      "no",
      betTarget.amount,
      customLimit,
    );
    const revision = `demo:${betTarget.predictionId}:${betTarget.amount}:${yesQuote.limitCostCoins}:${noQuote.limitCostCoins}`;
    return {
      predictionId: betTarget.predictionId,
      amount: betTarget.amount,
      limitCostCoins: betTarget.limitCostCoins ?? null,
      book: summary,
      yes:
        yesQuote.contracts > 0
          ? {
              kind: "ready",
              win: yesQuote.win,
              revision,
              limitCostCoins: yesQuote.limitCostCoins,
              matchedContracts: yesQuote.matchedContracts,
            }
          : { kind: "unavailable" },
      no:
        noQuote.contracts > 0
          ? {
              kind: "ready",
              win: noQuote.win,
              revision,
              limitCostCoins: noQuote.limitCostCoins,
              matchedContracts: noQuote.matchedContracts,
            }
          : { kind: "unavailable" },
    };
  }, [betTarget, demoEntries]);

  const [cardQuery, setCardQuery] = useState<string | null>(null);
  const [pricePrintingId, setPricePrintingId] = useState<string | null>(null);
  const demoCardItems = useMemo(() => {
    const all = demoEntries.map((entry) => entry.prediction.card);
    const needle = cardQuery?.trim().toLowerCase() ?? "";
    if (!needle) return all;
    return all.filter((card) =>
      `${card.name} ${card.setCode ?? ""} ${card.finish}`
        .toLowerCase()
        .includes(needle),
    );
  }, [demoEntries, cardQuery]);
  const demoPrice = useMemo(() => {
    if (!pricePrintingId) return null;
    const match = demoEntries.find(
      (entry) => entry.prediction.card.printingId === pricePrintingId,
    );
    return {
      printingId: pricePrintingId,
      state: "ready" as const,
      currentUsd: match?.prediction.currentUsd ?? "41.90",
    };
  }, [demoEntries, pricePrintingId]);

  const source: PredictionsSource = useMemo(
    () => ({
      status: "ready",
      balance: 8000,
      explore: {
        items: demoEntries.map((entry) => entry.prediction),
        state: "ready",
        isAppending: false,
        hasMore: false,
        loadMore: () => {},
      },
      mine: {
        bets: { items: [], state: "ready" },
        created: { items: [], state: "ready" },
      },
      failure: null,
      dismissFailure: () => {},
      quoteFor,
      quote,
      betBlock: null,
      placeBet: () => {},
      betPending: false,
      searchCards: setCardQuery,
      cards: {
        items: demoCardItems,
        state: "ready",
        isAppending: false,
        hasMore: false,
        loadMore: () => {},
      },
      checkPrice: setPricePrintingId,
      price: demoPrice,
      publish: () => {},
      publishPending: false,
      commandFailure: null,
      dismissCommandFailure: () => {},
      completed: null,
      dismissCompleted: () => {},
    }),
    [demoEntries, quoteFor, quote, demoCardItems, demoPrice],
  );

  return <PredictionsPage source={source} />;
}

function ConnectedPredictionsRoute(): ReactElement {
  return <PredictionsPage source={useConnectedPredictions()} />;
}

/** Market Listings, backed by the application API. */
export function ListingsRoute(): ReactElement {
  return <ListingsPage source={useConnectedListings()} />;
}

/** Market Supply, backed by the application API. */
export function SupplyRoute(): ReactElement {
  return <SupplyPage source={useConnectedSupply()} />;
}

/** Market Predictions, backed by the application API (with dev-only ?preview=demo). */
export function PredictionsRoute(): ReactElement {
  const location = useLocation();
  if (
    import.meta.env.DEV &&
    new URLSearchParams(location.search).get("preview") === "demo"
  ) {
    return <DemoPredictionsRoute />;
  }
  return <ConnectedPredictionsRoute />;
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
