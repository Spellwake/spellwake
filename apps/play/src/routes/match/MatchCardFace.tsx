import { useEffect, useState } from "react";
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
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    setFailed(false);
  }, [url]);

  if (!print || print.treatment.finish === "nonfoil") {
    if (failed) {
      return (
        <span
          className={className}
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            padding: "8px",
            textAlign: "center",
            background: "rgba(24, 21, 18, 0.94)",
            color: "#e6dcc8",
            fontSize: "12px",
            fontWeight: 600,
            lineHeight: 1.25,
          }}
        >
          {name}
        </span>
      );
    }
    return (
      <img
        src={url}
        alt={name}
        className={className}
        draggable={false}
        onError={() => setFailed(true)}
      />
    );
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
