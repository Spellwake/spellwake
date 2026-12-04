import type { ReactElement, SVGProps } from "react";
import {
  BoosterPack,
  BoxOpenFull,
  BoxTaped,
  CardsBlank,
  CrystalBall,
  History,
  LayerGroup,
  RankingStar,
  Tag,
  TrophyStar,
} from "../icons";

type IconProps = SVGProps<SVGSVGElement>;

/** Section glyphs backed by official Font Awesome 7.3.1 Classic Solid icons. */
export function DecksIcon(props: IconProps): ReactElement {
  return <LayerGroup {...props} />;
}
export function CardsIcon(props: IconProps): ReactElement {
  return <CardsBlank {...props} />;
}
export function PacksIcon(props: IconProps): ReactElement {
  return <BoosterPack {...props} />;
}
export function CubesIcon(props: IconProps): ReactElement {
  return <BoxTaped {...props} />;
}
export function ListingsIcon(props: IconProps): ReactElement {
  return <Tag {...props} />;
}
export function PredictionsIcon(props: IconProps): ReactElement {
  return <CrystalBall {...props} />;
}
export function SupplyIcon(props: IconProps): ReactElement {
  return <BoxOpenFull {...props} />;
}
export function SeasonIcon(props: IconProps): ReactElement {
  return <TrophyStar {...props} />;
}
export function StandingsIcon(props: IconProps): ReactElement {
  return <RankingStar {...props} />;
}
export function HistoryIcon(props: IconProps): ReactElement {
  return <History {...props} />;
}
