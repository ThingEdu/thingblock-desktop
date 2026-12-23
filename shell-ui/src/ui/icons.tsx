/** The mock-up's line icons (its `P` table): a 24 box, round caps, stroke 1.75 unless said otherwise. */
export const ICON_PATHS = {
  alert: 'M12 21a9 9 0 100-18 9 9 0 000 18zM12 7.500v5.500M12 16.500h.01',
  arrow: 'M5 12h14M13 6l6 6-6 6',
  back: 'M15 5l-7 7 7 7',
  blocks: 'M4 4.5h9v5H4zM4 9.5h14v5H4zM4 14.5h8v5H4z',
  book: 'M12 6.5C10.2 5.2 8 4.7 5 4.7v13c3 0 5.2.5 7 1.8 1.8-1.3 4-1.8 7-1.8v-13c-3 0-5.2.5-7 1.8zM12 6.5v13',
  bulb: 'M9.5 18h5M10.5 21h3M12 3a6 6 0 00-3.6 10.8c.7.5 1.1 1.3 1.1 2.2h5c0-.9.4-1.7 1.1-2.2A6 6 0 0012 3z',
  car: 'M5 11l1.6-4.2A2 2 0 018.5 5.5h7a2 2 0 011.9 1.3L19 11M3.5 11h17v6h-17zM7 17v2M17 17v2M7 14h.01M17 14h.01',
  check: 'M5 12.5l4.5 4.5L19 7.5',
  down: 'M6 9l6 6 6-6',
  ext: 'M9 6h9v9M18 6L7 17',
  gear: 'M12 15.2a3.2 3.2 0 100-6.4 3.2 3.2 0 000 6.4zM19 12a7 7 0 00-.1-1.3l2-1.5-2-3.4-2.3.9a7 7 0 00-2.2-1.3L14 3h-4l-.4 2.4a7 7 0 00-2.2 1.3l-2.3-.9-2 3.4 2 1.5a7 7 0 000 2.6l-2 1.5 2 3.4 2.3-.9a7 7 0 002.2 1.3L10 21h4l.4-2.4a7 7 0 002.2-1.3l2.3.9 2-3.4-2-1.5c.1-.4.1-.9.1-1.3z',
  hub: 'M3.5 14a2 2 0 012-2h13a2 2 0 012 2v4a2 2 0 01-2 2h-13a2 2 0 01-2-2zM7 16h.01M10.5 16h.01M7.5 6.2a6.5 6.5 0 019 0M9.8 8.6a3.2 3.2 0 014.4 0M17 12V9.5',
  lock: 'M7 11V8a5 5 0 0110 0v3M5.500 11h13v9.500h-13zM12 15v2',
  pin: 'M12 21s7-6.200 7-11.500a7 7 0 10-14 0C5 14.800 12 21 12 21zM12 12a2.500 2.500 0 100-5 2.500 2.500 0 000 5z',
  plug: 'M9 3v5M15 3v5M6 8h12v3a6 6 0 01-12 0zM12 17v4',
  refresh: 'M20 12a8 8 0 11-2.600-5.900M20 4v4.500h-4.500',
  swt: 'M6 3.5h12a2 2 0 012 2v13a2 2 0 01-2 2H6a2 2 0 01-2-2v-13a2 2 0 012-2zM10 8h4v8h-4z',
  wifioff: 'M3 3l18 18M2.500 9a14 14 0 014.300-2.900M10.500 5.100A14 14 0 0121.500 9M5.800 12.500a9 9 0 013.800-2.200M14.800 10.500a9 9 0 013.400 2M9 16a4.300 4.300 0 016 0M12 19.500h.01',
} as const;

export type IconName = keyof typeof ICON_PATHS;

export function Icon({ name, size = 24, stroke = 1.75 }: { name: IconName; size?: number; stroke?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={stroke}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      data-icon={name}
    >
      <path d={ICON_PATHS[name]} />
    </svg>
  );
}
