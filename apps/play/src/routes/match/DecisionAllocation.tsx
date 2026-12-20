import type { ReactNode } from "react";
import { AllocationTotal, Stepper } from "./DecisionCard";
import { DecisionWorkspace, type ChoiceFace } from "./DecisionStage";
import { useDecisionHistory } from "./use-decision-history";

type Draft = Readonly<Record<string, number>>;
type Row = {
  id: string;
  label: string;
  maximum: number;
  step: (draft: Draft, delta: 1 | -1) => Draft;
};

/** One reversible draft for amounts assigned to issued targets or events.
 * Each adapter retains its own bounds, validation and wire reply. */
export function DecisionAllocation({
  title, label, face, pending, rows, total, remaining, ready, confirm, children,
}: {
  title: string;
  label?: string;
  face?: ChoiceFace | null | undefined;
  pending: boolean;
  rows: Row[];
  total: number;
  remaining: (draft: Draft) => number;
  ready: (draft: Draft) => boolean;
  confirm: (draft: Draft) => void;
  children?: ReactNode;
}) {
  const [draft, edit, undo] = useDecisionHistory<Draft>(() => ({}));
  return (
    <DecisionWorkspace
      title={title}
      label={label ?? title}
      face={face}
      pending={pending}
      enabled={ready(draft)}
      onUndo={undo}
      onConfirm={() => confirm(draft)}
    >
      {children}
      {rows.map(row => (
        <Stepper
          key={row.id}
          label={row.label}
          value={draft[row.id] ?? 0}
          most={row.maximum}
          canAdd={row.step(draft, 1) !== draft}
          disabled={pending}
          onStep={delta => edit(current => row.step(current, delta))}
        />
      ))}
      <AllocationTotal assigned={total - remaining(draft)} total={total} />
    </DecisionWorkspace>
  );
}
