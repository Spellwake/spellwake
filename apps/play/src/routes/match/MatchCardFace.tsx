import type { visiblePrint } from "../../match/match-prints";
import { CardFace } from "../cards/CardFace";

/** Foils use a shared still in fans and the live tilt stage in inspection. */
export function MatchCardFace({
  url,
  name,
  print,
  className,
  inspecting = false,
}: {
  url: string;
  name: string;
  print: ReturnType<typeof visiblePrint>;
  className: string;
  inspecting?: boolean;
}) {
  if (!print || print.treatment.finish === "nonfoil") {
    return <img src={url} alt={name} className={className} draggable={false} />;
  }
  return (
    <CardFace
      url={url}
      name={name}
      finish={print.finish}
      setCode={print.setCode}
      collectorNumber={print.collectorNumber}
      layout={print.layout}
      promoTypes={print.promoTypes}
      borderColor={print.treatment.borderColor}
      squareCorners={print.squareCorners}
      interactiveFoil={inspecting}
      hideFinishTag
      loading={inspecting ? "eager" : "lazy"}
    />
  );
}
