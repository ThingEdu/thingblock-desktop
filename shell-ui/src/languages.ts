import type { Lang } from './i18n';

/** Each language is always written in itself. */
export const LANGUAGES: readonly { value: Lang; label: string }[] = [
  { value: 'vi', label: 'Tiếng Việt' },
  { value: 'en', label: 'English' },
];
