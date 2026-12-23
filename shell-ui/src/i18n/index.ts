import { useSyncExternalStore } from 'react';

export type Lang = 'vi' | 'en';

/** Keys of the home screen, the sign-in box and the messages around them. The other sign-in screens
 * (code, forgot, reset, new password, create) are still Vietnamese only. */
const vi = {
  'home.tile.thingblock': 'ThingBlock',
  'home.tile.notebook': 'Sổ tay',
  'home.tile.devices': 'Thiết bị',
  'home.tile.lock': 'Cần đăng nhập',
  'home.testBuild': 'Bản thử',
  'home.lang.label': 'Ngôn ngữ',
  'home.strip.offline': 'Ngoại tuyến',
  'home.strip.expired': 'Phiên đã hết, đăng nhập lại',
  'home.strip.signIn': 'Đăng nhập lại',
  'home.strip.disabled': 'Tài khoản này đang bị khoá. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.',
  'home.editorFailed': 'Không mở được cửa sổ lập trình. Hãy thử lại.',
  'home.signedOut': 'Đã đăng xuất khỏi ThingEdu trên máy này.',
  'home.notebook.opened': 'Đã mở trình duyệt. Làm xong thì quay lại đây.',
  'home.notebook.retryAfter': 'Thử lại sau {n} giây.',
  'home.notebook.noBrowser': 'Không mở được trình duyệt.',
  'home.notebook.notConfigured': 'Chưa kết nối được Sổ tay.',
  'home.notebook.failed': 'Không mở được Sổ tay. Hãy thử lại.',
  'login.email': 'Email hoặc mã học sinh',
  'login.password': 'Mật khẩu',
  'login.show': 'Hiện',
  'login.hide': 'Ẩn',
  'login.submit': 'Đăng nhập',
  'login.submitting': 'Đang đăng nhập…',
  'login.cancel': 'Huỷ',
  'login.forgot': 'Quên mật khẩu?',
  'login.noaccount': 'Chưa có tài khoản?',
  'login.create': 'Tạo tài khoản ↗',
  'login.hint': 'Đăng nhập để dùng',
  'login.browserOpened': 'Đã mở trình duyệt. Làm xong thì quay lại đây.',
  'login.missingEmail': 'Nhập email hoặc mã học sinh.',
  'login.missingPassword': 'Nhập mật khẩu.',
  'login.err.wrongEmail': 'Email hoặc mật khẩu chưa đúng.',
  'login.err.wrongId': 'Mã học sinh hoặc mật khẩu chưa đúng.',
  'login.err.locked': 'Đăng nhập bị tạm khoá vì nhập sai nhiều lần. Thử lại sau {n} phút.',
  'login.err.lockedStudent': 'Đăng nhập bị tạm khoá vì nhập sai nhiều lần. Thử lại sau {n} phút, hoặc nhờ mentor mở khoá.',
  'login.err.rateLimited': 'Bạn đã thử nhiều lần. Hãy chờ {n} phút rồi thử lại.',
  'login.err.offline': 'Chưa có mạng. Đăng nhập khi có mạng.',
  'login.err.timeout': 'Chưa kết nối được máy chủ tài khoản. ThingBlock vẫn dùng được.',
  'login.err.notConfigured': 'Chưa kết nối được máy chủ tài khoản. ThingBlock vẫn dùng được như khách.',
  'login.err.busy': 'Máy chủ tài khoản đang bận. Thử lại sau ít phút. ThingBlock vẫn dùng được.',
  'login.err.disabled': 'Tài khoản này đang bị khoá. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.',
  'login.err.support': 'Tài khoản này cần được hỗ trợ trước khi dùng. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.',
  'account.label': 'Tài khoản',
  'account.student': 'Học sinh',
  'account.you': 'Bạn',
  'account.logout': 'Đăng xuất',
  'account.keychainDenied': 'Lần sau sẽ cần đăng nhập lại.',
  'account.logoutConfirm.title': 'Đăng xuất?',
  'account.logoutConfirm.body': 'Cửa sổ lập trình sẽ đóng. Bạn sẽ được hỏi có lưu dự án không.',
  'common.close': 'Đóng',
  'devices.title': 'Thiết bị',
  'devices.status.connecting': 'Đang kết nối…',
  'devices.status.linking': 'Đang kết nối thiết bị…',
  'devices.status.ok': 'Đã kết nối',
  'devices.status.down': 'Chưa kết nối được dịch vụ',
  'devices.status.relogin': 'Cần đăng nhập lại',
  'devices.status.mismatch': 'Bản dựng và máy chủ không khớp',
  'devices.password.title': 'Nhập mật khẩu để dùng thiết bị',
  'devices.password.email': 'Email',
  'devices.password.continue': 'Tiếp tục',
  'devices.password.wrong': 'Mật khẩu chưa đúng.',
  'devices.password.busy': 'Thiết bị đang bận. Chờ vài giây rồi thử lại.',
  'devices.password.wait': 'Thử lại sau {n} giây.',
  'devices.state.on': 'Bật',
  'devices.state.off': 'Tắt',
  'devices.state.unknown': 'Chưa rõ',
  'devices.empty.title': 'Chưa có thiết bị',
  'devices.empty.hint': 'Muốn thêm thiết bị? Dùng ThingEdu trên điện thoại.',
} as const;

export type Key = keyof typeof vi;

const en: Record<Key, string> = {
  'home.tile.thingblock': 'ThingBlock',
  'home.tile.notebook': 'Notebook',
  'home.tile.devices': 'Devices',
  'home.tile.lock': 'Sign-in needed',
  'home.testBuild': 'Test build',
  'home.lang.label': 'Language',
  'home.strip.offline': 'Offline',
  'home.strip.expired': 'Session ended, sign in again',
  'home.strip.signIn': 'Sign in again',
  'home.strip.disabled': 'This account is locked. Contact ThingEdu support or your center admin by email.',
  'home.editorFailed': 'Could not open the programming window. Please try again.',
  'home.signedOut': 'Signed out of ThingEdu on this computer.',
  'home.notebook.opened': 'Browser opened. Come back here when you are done.',
  'home.notebook.retryAfter': 'Try again in {n} seconds.',
  'home.notebook.noBrowser': 'Could not open the browser.',
  'home.notebook.notConfigured': 'Notebook is not available yet.',
  'home.notebook.failed': 'Could not open Notebook. Please try again.',
  'login.email': 'Email or student ID',
  'login.password': 'Password',
  'login.show': 'Show',
  'login.hide': 'Hide',
  'login.submit': 'Sign in',
  'login.submitting': 'Signing in…',
  'login.cancel': 'Cancel',
  'login.forgot': 'Forgot password?',
  'login.noaccount': 'No account?',
  'login.create': 'Create one ↗',
  'login.hint': 'Sign in to use',
  'login.browserOpened': 'Browser opened. Come back here when you are done.',
  'login.missingEmail': 'Enter your email or student ID.',
  'login.missingPassword': 'Enter your password.',
  'login.err.wrongEmail': 'Email or password is incorrect.',
  'login.err.wrongId': 'Student ID or password is incorrect.',
  'login.err.locked': 'Sign-in is paused after too many wrong tries. Try again in {n} minutes.',
  'login.err.lockedStudent': 'Sign-in is paused after too many wrong tries. Try again in {n} minutes, or ask your mentor to unlock it.',
  'login.err.rateLimited': 'Too many tries. Wait {n} minutes and try again.',
  'login.err.offline': 'No network. Sign in when you are online.',
  'login.err.timeout': 'Could not reach the account server. ThingBlock still works.',
  'login.err.notConfigured': 'Could not reach the account server. ThingBlock still works as a guest.',
  'login.err.busy': 'The account server is busy. Try again in a few minutes. ThingBlock still works.',
  'login.err.disabled': 'This account is locked. Contact ThingEdu support or your center admin by email.',
  'login.err.support': 'This account needs support before it can be used. Contact ThingEdu support or your center admin by email.',
  'account.label': 'Account',
  'account.student': 'Student',
  'account.you': 'You',
  'account.logout': 'Sign out',
  'account.keychainDenied': 'You will need to sign in again next time.',
  'account.logoutConfirm.title': 'Sign out?',
  'account.logoutConfirm.body': 'The programming window will close. You will be asked whether to save your project.',
  'common.close': 'Close',
  'devices.title': 'Devices',
  'devices.status.connecting': 'Connecting…',
  'devices.status.linking': 'Connecting to your devices…',
  'devices.status.ok': 'Connected',
  'devices.status.down': "Can't reach the device service",
  'devices.status.relogin': 'Sign in again',
  'devices.status.mismatch': 'App and server versions do not match',
  'devices.password.title': 'Enter your password to use devices',
  'devices.password.email': 'Email',
  'devices.password.continue': 'Continue',
  'devices.password.wrong': 'Password is incorrect.',
  'devices.password.busy': 'Devices are busy. Wait a few seconds and try again.',
  'devices.password.wait': 'Try again in {n} seconds.',
  'devices.state.on': 'On',
  'devices.state.off': 'Off',
  'devices.state.unknown': 'Unknown',
  'devices.empty.title': 'No devices yet',
  'devices.empty.hint': 'Want to add a device? Use ThingEdu on your phone.',
};

export const TABLES: Record<Lang, Record<Key, string>> = { vi, en };

const STORAGE_KEY = 'thingedu.lang.chosen';
/** Where builds up to 13/12 kept the choice. Test runs left `en` there on the team's machines,
 * so it is dropped once and the app opens in Vietnamese until the person chooses again. */
const DROPPED_KEY = 'thingedu.lang';

function dropOldChoice(): void {
  try {
    const old = window.localStorage.getItem(DROPPED_KEY);
    if (old === null) return;
    window.localStorage.removeItem(DROPPED_KEY);
    // The editor was given that English together with the home screen.
    if (old === 'en' && window.localStorage.getItem(EDITOR_LOCALE_KEY) === 'en') {
      window.localStorage.setItem(EDITOR_LOCALE_KEY, 'vi');
    }
  } catch {
    // No storage: there is no old choice either.
  }
}

function load(): Lang {
  try {
    const saved = window.localStorage.getItem(STORAGE_KEY);
    if (saved === 'vi' || saved === 'en') return saved;
  } catch {
    // Storage can be missing or blocked: the default applies.
  }
  // Vietnamese for everyone, also on a computer set to English.
  return 'vi';
}

/**
 * The editor keeps its own language in `localStorage` (`thingblock.locale`, read by its
 * `detect-locale`); both windows share the app's origin, so the home screen can set it. The rule:
 * the person's last explicit choice wins. Changing the language here writes it; starting the app
 * writes it only when the editor has none yet, so a language chosen from the editor's own menu is
 * never overwritten by a restart.
 */
export const EDITOR_LOCALE_KEY = 'thingblock.locale';

function shareWithEditor(lang: Lang, onlyIfMissing: boolean): void {
  try {
    if (onlyIfMissing && window.localStorage.getItem(EDITOR_LOCALE_KEY)) return;
    window.localStorage.setItem(EDITOR_LOCALE_KEY, lang);
  } catch {
    // No storage: the editor keeps its own default.
  }
}

dropOldChoice();
let current: Lang = load();
shareWithEditor(current, true);
const listeners = new Set<() => void>();

export function getLang(): Lang {
  return current;
}

export function setLang(lang: Lang): void {
  if (lang === current) return;
  current = lang;
  try {
    window.localStorage.setItem(STORAGE_KEY, lang);
  } catch {
    // Not kept for next time; still applies now.
  }
  document.documentElement.lang = lang;
  shareWithEditor(lang, false);
  listeners.forEach((l) => l());
}

/** Re-render when the language changes. */
export function useLang(): Lang {
  return useSyncExternalStore(
    (cb) => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
    getLang,
    getLang,
  );
}

/** The text for `key` in the current language; `{n}` style variables are filled from `vars`. */
export function t(key: Key, vars: Record<string, string | number> = {}): string {
  return TABLES[current][key].replace(/\{(\w+)\}/g, (_, name: string) => String(vars[name] ?? ''));
}
