import { useSyncExternalStore } from 'react';

export type Lang = 'vi' | 'en';

/** Every text of the shell (home window), in both languages. */
const vi = {
  'home.tile.thingblock': 'ThingBlock',
  'home.tile.notebook': 'Thing Notebook',
  'home.tile.devices': 'Thiết bị',
  'home.tile.remote': 'Thing Remote',
  'nav.home': 'Trang chủ',
  'products.title': 'Sản phẩm',
  'product.thingblock.line': 'Lập trình kéo thả cho robot.',
  'product.notebook.line': 'Sổ tay ghi lại bài học.',
  'product.remote.line': 'Điều khiển robot, xe.',
  'home.hero.eyebrow': 'Giáo dục STEM',
  'home.hero.title': 'Học bằng cách làm.',
  'band.title': 'Thiết bị trong lớp',
  'band.intro': 'Đèn, công tắc, bộ điều khiển trung tâm',
  'band.count': '{n} thiết bị · {on} đang bật',
  'band.countOne': '{n} thiết bị · {on} đang bật',
  'login.account': 'Tài khoản ThingEdu',
  'login.firstOffline': 'Chưa có mạng. Lần đăng nhập đầu cần có mạng.',
  'remote.sub': 'Điều khiển robot, xe qua Bluetooth',
  'remote.soon': 'Sắp có',
  'home.offline': 'Chưa có mạng',
  'home.editorFailed': 'Không mở được cửa sổ lập trình. Hãy thử lại.',
  'home.notebook.opened': 'Đã mở Thing Notebook trong trình duyệt.',
  'home.notebook.retryAfter': 'Thử lại sau {n} giây.',
  'home.notebook.noBrowser': 'Không mở được trình duyệt.',
  'home.notebook.notConfigured': 'Chưa kết nối được Thing Notebook.',
  'home.notebook.failed': 'Không mở được Thing Notebook. Hãy thử lại.',
  'session.ended': 'Hết phiên đăng nhập.',
  'session.restoring': 'Đang kiểm tra phiên đăng nhập…',
  'session.unsaved': 'Cửa sổ ThingBlock vẫn đang mở. Quay lại để lưu bài.',
  'session.backToEditor': 'Về cửa sổ ThingBlock',
  'session.disabled': 'Tài khoản này đang bị khoá. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.',
  'toast.browserOpened': 'Đã mở trình duyệt.',
  'toast.passwordChanged': 'Đã đổi mật khẩu.',
  'toast.codeSent': 'Đã gửi lại mã.',
  'common.back': 'Quay lại',
  'login.email': 'Email hoặc mã học sinh',
  'login.password': 'Mật khẩu',
  'login.show': 'Hiện',
  'login.hide': 'Ẩn',
  'login.submit': 'Đăng nhập',
  'login.submitting': 'Đang đăng nhập…',
  'login.cancel': 'Huỷ',
  'login.forgot': 'Quên mật khẩu?',
  'login.create': 'Tạo tài khoản',
  'login.missingEmail': 'Nhập email hoặc mã học sinh.',
  'login.missingPassword': 'Nhập mật khẩu.',
  'login.err.wrongEmail': 'Email hoặc mật khẩu chưa đúng.',
  'login.err.wrongId': 'Mã học sinh hoặc mật khẩu chưa đúng.',
  'login.err.locked': 'Đăng nhập bị tạm khoá vì nhập sai nhiều lần. Thử lại sau {n} phút.',
  'login.err.lockedStudent': 'Đăng nhập bị tạm khoá vì nhập sai nhiều lần. Thử lại sau {n} phút, hoặc nhờ mentor mở khoá.',
  'login.err.rateLimited': 'Bạn đã thử nhiều lần. Hãy chờ {n} phút rồi thử lại.',
  'login.err.offline': 'Chưa có mạng. Đăng nhập khi có mạng.',
  'login.err.timeout': 'Chưa kết nối được máy chủ tài khoản.',
  'login.err.notConfigured': 'Chưa kết nối được máy chủ tài khoản.',
  'login.err.busy': 'Máy chủ tài khoản đang bận. Thử lại sau ít phút.',
  'login.err.disabled': 'Tài khoản này đang bị khoá. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.',
  'login.err.support': 'Tài khoản này cần được hỗ trợ trước khi dùng. Liên hệ email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.',
  'web.unreachable': 'Chưa kết nối được trang web.',
  'web.manual': 'Không mở được trình duyệt. Hãy gõ địa chỉ này vào trình duyệt:',
  'web.copy': 'Sao chép',
  'web.copied': 'Đã sao chép',
  'forgot.title': 'Quên mật khẩu',
  'forgot.email': 'Email',
  'forgot.placeholder': 'ten@email.com',
  'forgot.send': 'Gửi mã',
  'forgot.student': 'Học sinh: nhờ mentor đặt lại mật khẩu.',
  'forgot.sending': 'Đang gửi…',
  'reset.title': 'Mật khẩu mới',
  'reset.code': 'Mã',
  'reset.password': 'Mật khẩu mới',
  'reset.passwordHint': 'Từ 6 ký tự',
  'reset.submit': 'Đổi mật khẩu',
  'reset.submitting': 'Đang đặt mật khẩu…',
  'reset.resend': 'Gửi lại mã',
  'code.resendIn': 'Gửi lại mã sau {time}',
  'code.title': 'Nhập mã trong email',
  'code.lead': 'Email {email} chưa nhập mã. Hãy nhập mã 6 ký tự trong email để vào.',
  'code.mail': 'Mở thư từ Rogo Solutions, tiêu đề "Account Verification Code".',
  'code.label': 'Mã 6 ký tự',
  'code.hint': 'Chép mã trong thư rồi dán vào đây.',
  'code.short': 'Mã gồm 6 ký tự, chữ và số.',
  'code.submit': 'Xác nhận',
  'code.submitting': 'Đang xác nhận…',
  'code.new': 'Gửi mã mới',
  'code.sentTo': 'Đã gửi mã mới tới {email}. Hãy dùng mã trong thư mới nhất.',
  'code.lifetime': 'Mã gửi lúc đăng ký chỉ dùng được 15 phút.',
  'help.title': 'Không thấy thư?',
  'help.wait': 'Đợi 1–2 phút.',
  'help.spam': 'Xem mục Thư rác (Spam) và Quảng cáo (Promotions), tìm "Rogo".',
  'help.check': 'Email đúng chưa?',
  'help.edit': 'Sửa email',
  'help.still': 'Vẫn chưa có:',
  'help.blocked': 'Email của trường hoặc cơ quan có thể chặn thư lạ. Hãy dùng email cá nhân, hoặc nhờ bộ phận IT cho phép no-reply@rogo.com.vn.',
  'help.contact': 'Cần giúp: email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn.',
  'help.entered': 'Đã nhập mã rồi?',
  'change.title': 'Đặt mật khẩu mới',
  'change.lead': 'Mật khẩu hiện tại là mật khẩu tạm do mentor cấp. Em đặt mật khẩu mới của riêng em.',
  'change.password': 'Mật khẩu mới',
  'change.again': 'Nhập lại mật khẩu mới',
  'change.mismatch': 'Hai mật khẩu chưa giống nhau.',
  'change.submit': 'Lưu mật khẩu mới',
  'change.submitting': 'Đang lưu…',
  'notice.emailHasCode': 'Email đã nhập mã. Đăng nhập bằng mật khẩu của bạn.',
  'notice.changeExpired': 'Đã quá 10 phút. Đăng nhập lại bằng mật khẩu tạm.',
  'notice.oneMoreStep': 'Mật khẩu đã đổi. Còn một bước: nhập mã chúng tôi vừa gửi tới {email}.',
  'err.codeInvalid': 'Mã chưa đúng hoặc đã hết hạn. Hãy dùng mã trong thư mới nhất, hoặc bấm Gửi mã mới.',
  'err.codeLimitEmail': 'Bạn đã xin mã nhiều lần trong 1 giờ qua. Hãy dùng mã trong thư mới nhất, hoặc thử lại sau {n} phút.',
  'err.codeOffline': 'Chưa kết nối được. Mã bạn gõ vẫn còn, bấm Xác nhận lại sau ít phút.',
  'err.emailShape': 'Email chưa đúng. Kiểm tra lại dấu @ và phần đuôi, ví dụ gmail.com.',
  'err.forgotLimit': 'Bạn đã xin mã nhiều lần. Thử lại sau {n} phút.',
  'err.forgotOffline': 'Chưa kết nối được. Bấm Gửi mã lại sau ít phút.',
  'err.weakShort': 'Mật khẩu cần ít nhất 6 ký tự.',
  'err.weakSameCurrent': 'Mật khẩu mới phải khác mật khẩu hiện tại.',
  'err.weakSameTemp': 'Mật khẩu mới phải khác mật khẩu tạm.',
  'err.weakCommon': 'Mật khẩu này quá dễ đoán. Hãy chọn mật khẩu khác.',
  'err.resetOffline': 'Chưa kết nối được. Mã và mật khẩu bạn gõ vẫn còn, bấm lại sau ít phút.',
  'account.label': 'Tài khoản',
  'account.student': 'Học sinh',
  'account.you': 'Bạn',
  'account.language': 'Ngôn ngữ',
  'account.version': 'Phiên bản',
  'account.logout': 'Đăng xuất',
  'account.keychainDenied': 'Lần sau sẽ cần đăng nhập lại.',
  'account.logoutConfirm.title': 'Đăng xuất?',
  'devices.title': 'Thiết bị',
  'devices.refresh': 'Làm mới',
  'devices.status.linking': 'Đang kết nối thiết bị…',
  'devices.status.down': 'Chưa kết nối được dịch vụ',
  'devices.error.title': 'Chưa kết nối được thiết bị',
  'devices.retry': 'Thử lại',
  'devices.room.none': 'Chưa xếp nhóm',
  'devices.password.title': 'Nhập mật khẩu để dùng thiết bị',
  'devices.password.email': 'Email',
  'devices.password.continue': 'Tiếp tục',
  'devices.password.wrong': 'Mật khẩu chưa đúng.',
  'devices.password.busy': 'Thiết bị đang bận. Chờ vài giây rồi thử lại.',
  'devices.password.wait': 'Thử lại sau {n} giây.',
  'devices.state.on': 'Bật',
  'devices.state.off': 'Tắt',
  'devices.empty.title': 'Chưa có thiết bị',
  'devices.empty.hint': 'Thêm bằng app ThingEdu trên điện thoại.',
  'devices.sub': 'Đèn, công tắc, cảm biến dùng trong bài học',
  'devices.loading': 'Đang tải thiết bị…',
  'devices.filter.all': 'Tất cả',
  'devices.filter.none': 'Không có thiết bị phù hợp với bộ lọc.',
  'devices.group.switches': 'Công tắc / Ổ cắm',
  'devices.group.lights': 'Đèn',
  'devices.group.other': 'Thiết bị khác',
  'devices.count': '{n} thiết bị',
  'devices.countOne': '{n} thiết bị',
  'devices.kind.light': 'Đèn',
  'devices.kind.switch': 'Công tắc',
  'devices.kind.plug': 'Ổ cắm',
  'devices.kind.curtain': 'Rèm',
  'devices.kind.ac': 'Máy lạnh',
  'devices.kind.fan': 'Quạt',
  'devices.kind.tv': 'Tivi',
  'devices.kind.button': 'Nút bấm',
  'devices.kind.sensor': 'Cảm biến',
  'devices.kind.other': 'Khác',
  'devices.state.unknown': 'Chưa rõ trạng thái',
  'devices.state.sending': 'Đang gửi…',
  'devices.state.noAnswer': 'Không phản hồi',
  'devices.send.retry': 'Thử lại',
  'devices.overview.title': 'Trong lớp',
  'devices.overview.groups': 'Nhóm',
  'devices.overview.on': 'Đang bật',
  'devices.overview.off': 'Đang tắt',
  'devices.location': 'Lớp học',
} as const;

export type Key = keyof typeof vi;

const en: Record<Key, string> = {
  'home.tile.thingblock': 'ThingBlock',
  'home.tile.notebook': 'Thing Notebook',
  'home.tile.devices': 'Devices',
  'home.tile.remote': 'Thing Remote',
  'nav.home': 'Home',
  'products.title': 'Products',
  'product.thingblock.line': 'Block coding for robots.',
  'product.notebook.line': 'A notebook for lessons.',
  'product.remote.line': 'Drive robots and cars.',
  'home.hero.eyebrow': 'STEM education',
  'home.hero.title': 'Learn by making.',
  'band.title': 'Class devices',
  'band.intro': 'Lights, switches, central controller',
  'band.count': '{n} devices · {on} on',
  'band.countOne': '{n} device · {on} on',
  'login.account': 'ThingEdu account',
  'login.firstOffline': 'No network. The first sign-in needs a connection.',
  'remote.sub': 'Drive robots and cars over Bluetooth',
  'remote.soon': 'Coming soon',
  'home.offline': 'No network',
  'home.editorFailed': 'Could not open the programming window. Please try again.',
  'home.notebook.opened': 'Thing Notebook opened in your browser.',
  'home.notebook.retryAfter': 'Try again in {n} seconds.',
  'home.notebook.noBrowser': 'Could not open the browser.',
  'home.notebook.notConfigured': 'Thing Notebook is not available yet.',
  'home.notebook.failed': 'Could not open Thing Notebook. Please try again.',
  'session.ended': 'Session ended.',
  'session.restoring': 'Checking your sign-in…',
  'session.unsaved': 'The ThingBlock window is still open. Go back to save your work.',
  'session.backToEditor': 'Back to ThingBlock',
  'session.disabled': 'This account is locked. Contact ThingEdu support or your center admin by email.',
  'toast.browserOpened': 'Browser opened.',
  'toast.passwordChanged': 'Password changed.',
  'toast.codeSent': 'Code sent again.',
  'common.back': 'Back',
  'login.email': 'Email or student ID',
  'login.password': 'Password',
  'login.show': 'Show',
  'login.hide': 'Hide',
  'login.submit': 'Sign in',
  'login.submitting': 'Signing in…',
  'login.cancel': 'Cancel',
  'login.forgot': 'Forgot password?',
  'login.create': 'Create account',
  'login.missingEmail': 'Enter your email or student ID.',
  'login.missingPassword': 'Enter your password.',
  'login.err.wrongEmail': 'Email or password is incorrect.',
  'login.err.wrongId': 'Student ID or password is incorrect.',
  'login.err.locked': 'Sign-in is paused after too many wrong tries. Try again in {n} minutes.',
  'login.err.lockedStudent': 'Sign-in is paused after too many wrong tries. Try again in {n} minutes, or ask your mentor to unlock it.',
  'login.err.rateLimited': 'Too many tries. Wait {n} minutes and try again.',
  'login.err.offline': 'No network. Sign in when you are online.',
  'login.err.timeout': 'Could not reach the account server.',
  'login.err.notConfigured': 'Could not reach the account server.',
  'login.err.busy': 'The account server is busy. Try again in a few minutes.',
  'login.err.disabled': 'This account is locked. Contact ThingEdu support or your center admin by email.',
  'login.err.support': 'This account needs support before it can be used. Contact ThingEdu support or your center admin by email.',
  'web.unreachable': 'Could not reach the web page.',
  'web.manual': 'Could not open the browser. Type this address into your browser:',
  'web.copy': 'Copy',
  'web.copied': 'Copied',
  'forgot.title': 'Forgot password',
  'forgot.email': 'Email',
  'forgot.placeholder': 'name@email.com',
  'forgot.send': 'Send code',
  'forgot.student': 'Students: ask your mentor to reset the password.',
  'forgot.sending': 'Sending…',
  'reset.title': 'New password',
  'reset.code': 'Code',
  'reset.password': 'New password',
  'reset.passwordHint': 'At least 6 characters',
  'reset.submit': 'Change password',
  'reset.submitting': 'Setting the password…',
  'reset.resend': 'Resend code',
  'code.resendIn': 'Resend code in {time}',
  'code.title': 'Enter the code from the email',
  'code.lead': '{email} has not entered its code yet. Enter the 6-character code from the email to get in.',
  'code.mail': 'Open the email from Rogo Solutions, subject "Account Verification Code".',
  'code.label': '6-character code',
  'code.hint': 'Copy the code from the email and paste it here.',
  'code.short': 'The code has 6 characters, letters and digits.',
  'code.submit': 'Confirm',
  'code.submitting': 'Checking…',
  'code.new': 'Send a new code',
  'code.sentTo': 'A new code was sent to {email}. Use the code in the latest email.',
  'code.lifetime': 'The code sent at sign-up works for 15 minutes only.',
  'help.title': 'No email?',
  'help.wait': 'Wait 1–2 minutes.',
  'help.spam': 'Look in Spam and Promotions, search for "Rogo".',
  'help.check': 'Is the email right?',
  'help.edit': 'Change email',
  'help.still': 'Still nothing:',
  'help.blocked': 'School or work mail may block unknown senders. Use a personal email, or ask IT to allow no-reply@rogo.com.vn.',
  'help.contact': 'Need help: ThingEdu support by email or your center admin.',
  'help.entered': 'Already entered the code?',
  'change.title': 'Set a new password',
  'change.lead': 'Your current password is a temporary one from your mentor. Set a new password of your own.',
  'change.password': 'New password',
  'change.again': 'Enter the new password again',
  'change.mismatch': 'The two passwords do not match.',
  'change.submit': 'Save new password',
  'change.submitting': 'Saving…',
  'notice.emailHasCode': 'The code is already entered. Sign in with your password.',
  'notice.changeExpired': 'More than 10 minutes have passed. Sign in again with the temporary password.',
  'notice.oneMoreStep': 'Password changed. One more step: enter the code we just sent to {email}.',
  'err.codeInvalid': 'The code is wrong or has expired. Use the code in the latest email, or send a new one.',
  'err.codeLimitEmail': 'You asked for a code many times in the last hour. Use the code in the latest email, or try again in {n} minutes.',
  'err.codeOffline': 'Could not connect. Your code is still there; press Confirm again in a few minutes.',
  'err.emailShape': 'The email is not right. Check the @ and the ending, for example gmail.com.',
  'err.forgotLimit': 'You asked for a code many times. Try again in {n} minutes.',
  'err.forgotOffline': 'Could not connect. Press Send code again in a few minutes.',
  'err.weakShort': 'The password needs at least 6 characters.',
  'err.weakSameCurrent': 'The new password must differ from the current one.',
  'err.weakSameTemp': 'The new password must differ from the temporary one.',
  'err.weakCommon': 'This password is too easy to guess. Choose another one.',
  'err.resetOffline': 'Could not connect. Your code and password are still there; try again in a few minutes.',
  'account.label': 'Account',
  'account.student': 'Student',
  'account.you': 'You',
  'account.language': 'Language',
  'account.version': 'Version',
  'account.logout': 'Sign out',
  'account.keychainDenied': 'You will need to sign in again next time.',
  'account.logoutConfirm.title': 'Sign out?',
  'devices.title': 'Devices',
  'devices.refresh': 'Refresh',
  'devices.status.linking': 'Connecting to your devices…',
  'devices.status.down': 'Can\'t reach the device service',
  'devices.error.title': 'Can’t reach your devices',
  'devices.retry': 'Try again',
  'devices.room.none': 'Ungrouped',
  'devices.password.title': 'Enter your password to use devices',
  'devices.password.email': 'Email',
  'devices.password.continue': 'Continue',
  'devices.password.wrong': 'Password is incorrect.',
  'devices.password.busy': 'Devices are busy. Wait a few seconds and try again.',
  'devices.password.wait': 'Try again in {n} seconds.',
  'devices.state.on': 'On',
  'devices.state.off': 'Off',
  'devices.empty.title': 'No devices yet',
  'devices.empty.hint': 'Add them with the ThingEdu phone app.',
  'devices.sub': 'Lights, switches and sensors for lessons',
  'devices.loading': 'Loading devices…',
  'devices.filter.all': 'All',
  'devices.filter.none': 'No devices match the filter.',
  'devices.group.switches': 'Switches / Outlets',
  'devices.group.lights': 'Lights',
  'devices.group.other': 'Other devices',
  'devices.count': '{n} devices',
  'devices.countOne': '{n} device',
  'devices.kind.light': 'Light',
  'devices.kind.switch': 'Switch',
  'devices.kind.plug': 'Outlet',
  'devices.kind.curtain': 'Curtain',
  'devices.kind.ac': 'Air conditioner',
  'devices.kind.fan': 'Fan',
  'devices.kind.tv': 'TV',
  'devices.kind.button': 'Button',
  'devices.kind.sensor': 'Sensor',
  'devices.kind.other': 'Other',
  'devices.state.unknown': 'Unknown status',
  'devices.state.sending': 'Sending…',
  'devices.state.noAnswer': 'No response',
  'devices.send.retry': 'Retry',
  'devices.overview.title': 'In this class',
  'devices.overview.groups': 'Groups',
  'devices.overview.on': 'On',
  'devices.overview.off': 'Off',
  'devices.location': 'Classroom',
};

export const TABLES: Record<Lang, Record<Key, string>> = { vi, en };

const STORAGE_KEY = 'thingedu.lang.chosen';
/** Where builds up to 13/12 kept the choice. Test runs left `en` there on the team's machines,
 * so it is dropped and the app opens in Vietnamese until the person chooses again. */
const DROPPED_KEY = 'thingedu.lang';

function dropOldChoice(): void {
  try {
    window.localStorage.removeItem(DROPPED_KEY);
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
 * `detect-locale`); both windows share the app's origin, so the home screen can set it. The home
 * screen's language is the only source: it is written at every start and at every choice, also when
 * the person picks the language already in use.
 */
export const EDITOR_LOCALE_KEY = 'thingblock.locale';

function shareWithEditor(lang: Lang): void {
  try {
    window.localStorage.setItem(EDITOR_LOCALE_KEY, lang);
  } catch {
    // No storage: the editor keeps its own default.
  }
}

dropOldChoice();
let current: Lang = load();
shareWithEditor(current);
const listeners = new Set<() => void>();

export function getLang(): Lang {
  return current;
}

export function setLang(lang: Lang): void {
  shareWithEditor(lang);
  if (lang === current) return;
  current = lang;
  try {
    window.localStorage.setItem(STORAGE_KEY, lang);
  } catch {
    // Not kept for next time; still applies now.
  }
  document.documentElement.lang = lang;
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
