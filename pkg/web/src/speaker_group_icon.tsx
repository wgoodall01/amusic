/** Phosphor's hi-fi speaker with another behind it, in its "light" weight. Phosphor has none for a group. */
export function SpeakerGroupIcon({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 256 256"
      className={className}
      fill="none"
      stroke="currentColor"
      strokeWidth="12"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <rect x="41" y="62" width="122" height="164" rx="8" />
      <circle cx="102" cy="163" r="30" />
      <circle cx="102" cy="100" r="10" fill="currentColor" stroke="none" />
      <path d="M93 62V38a8 8 0 0 1 8-8h106a8 8 0 0 1 8 8v148a8 8 0 0 1-8 8h-44" />
    </svg>
  );
}
