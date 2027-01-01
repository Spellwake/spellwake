/** Render the displayed amount stably without remounting or vertical layout bounce. */
export function AmountDigits({ value }: { value: number | string }) {
  return <span>{value}</span>;
}
