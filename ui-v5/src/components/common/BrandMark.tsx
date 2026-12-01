interface BrandMarkProps {
  size?: number;
  class?: string;
  framed?: boolean;
}

/**
 * PR#1 Signature Omnia Diamond Brand Mark:
 * crisp 24x24 geometric diamond + center node in warm amber gold (`--accent-text`),
 * optionally nested inside PR#1's `26x26` soft amber `.brand__mark` badge.
 */
export function BrandMark(props: BrandMarkProps) {
  const s = () => props.size ?? 16;
  const svg = () => (
    <svg
      width={s()}
      height={s()}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.8"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
      class={props.framed ? 'shrink-0' : props.class}
    >
      <path d="M12 2.8 21.2 12 12 21.2 2.8 12Z" />
      <circle cx="12" cy="12" r="2.6" fill="currentColor" stroke="none" />
    </svg>
  );

  if (props.framed) {
    return (
      <span
        class={`brand__mark ${props.class ?? ''}`.trim()}
        aria-hidden="true"
      >
        {svg()}
      </span>
    );
  }
  return svg();
}
