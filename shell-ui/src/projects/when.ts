import { t, type Lang } from '../i18n';

const sameDay = (a: Date, b: Date) =>
  a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();

/** "09:35 hôm nay", "Hôm qua", "20/12"; with the year when it is another one. */
export function when(iso: string, lang: Lang, now = new Date()): string {
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return '';
  const locale = lang === 'vi' ? 'vi-VN' : 'en-GB';
  if (sameDay(at, now)) {
    const time = new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).format(at);
    return t('projects.today', { time });
  }
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (sameDay(at, yesterday)) return t('projects.yesterday');
  // Written out: the locale data of some engines puts a dash between day and month.
  const two = (n: number) => String(n).padStart(2, '0');
  const date = `${two(at.getDate())}/${two(at.getMonth() + 1)}`;
  return at.getFullYear() === now.getFullYear() ? date : `${date}/${at.getFullYear()}`;
}
