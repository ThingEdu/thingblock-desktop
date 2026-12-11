import type { IdentityError } from './identity';

/** Vocabulary follows the Thing Notebook v2 glossary: "mentor", "mã trong email", "mã 6 ký tự". */
export const SUPPORT = 'email hỗ trợ ThingEdu hoặc quản trị trung tâm của bạn';

export const minutes = (seconds?: number | null) => Math.max(1, Math.ceil((seconds ?? 0) / 60));

export const NETWORK_DOWN = 'Chưa có mạng. ThingBlock vẫn dùng được; đăng nhập khi có mạng.';
export const SERVICE_BUSY =
  'Máy chủ tài khoản đang bận. Thử lại sau ít phút. ThingBlock vẫn dùng được.';
export const NOT_CONFIGURED =
  'Chưa kết nối được máy chủ tài khoản. ThingBlock vẫn dùng được như khách.';
export const TIMED_OUT = 'Chưa kết nối được máy chủ tài khoản. ThingBlock vẫn dùng được.';

/** Failures that mean the same on every screen. */
function common(e: IdentityError): string | null {
  switch (e.code) {
    case 'offline':
      return NETWORK_DOWN;
    case 'timeout':
      return TIMED_OUT;
    case 'not_configured':
      return NOT_CONFIGURED;
    case 'busy':
      return SERVICE_BUSY;
    case 'account_disabled':
      return `Tài khoản này đang bị khoá. Liên hệ ${SUPPORT}.`;
    case 'account_support':
      return `Tài khoản này cần được hỗ trợ trước khi dùng. Liên hệ ${SUPPORT}.`;
    default:
      return null;
  }
}

/** B1: sign-in. `hasAt` is whether the person typed an email (adult) or a student login. */
export function loginError(e: IdentityError, hasAt: boolean): string {
  switch (e.code) {
    case 'invalid_credentials':
      return hasAt ? 'Email hoặc mật khẩu chưa đúng.' : 'Mã học sinh hoặc mật khẩu chưa đúng.';
    case 'locked':
      return `Đăng nhập bị tạm khoá vì nhập sai nhiều lần. Thử lại sau ${minutes(e.retryAfterSec)} phút${
        hasAt ? '' : ', hoặc nhờ mentor mở khoá'
      }.`;
    case 'rate_limited':
      return `Bạn đã thử nhiều lần. Hãy chờ ${minutes(e.retryAfterSec)} phút rồi thử lại.`;
    case 'offline':
      return 'Chưa có mạng. Đăng nhập khi có mạng.';
    default:
      return common(e) ?? SERVICE_BUSY;
  }
}

/** B2: the code from the mail. */
export function codeError(e: IdentityError): string {
  switch (e.code) {
    case 'code_invalid':
      return 'Mã chưa đúng hoặc đã hết hạn. Hãy dùng mã trong thư mới nhất, hoặc bấm Gửi mã mới.';
    case 'rate_limited':
      return e.retryAfterSec && e.scope === 'email'
        ? `Bạn đã xin mã nhiều lần trong 1 giờ qua. Hãy dùng mã trong thư mới nhất, hoặc thử lại sau ${minutes(
            e.retryAfterSec,
          )} phút.`
        : `Bạn đã thử nhiều lần. Hãy chờ ${minutes(e.retryAfterSec)} phút rồi thử lại.`;
    case 'offline':
    case 'timeout':
      return 'Chưa kết nối được. Mã bạn gõ vẫn còn, bấm Xác nhận lại sau ít phút.';
    default:
      return common(e) ?? SERVICE_BUSY;
  }
}

/** B3a: asking for the reset code. */
export function forgotError(e: IdentityError): string {
  switch (e.code) {
    case 'validation':
      return 'Email chưa đúng. Kiểm tra lại dấu @ và phần đuôi, ví dụ gmail.com.';
    case 'rate_limited':
      return `Bạn đã xin mã nhiều lần. Thử lại sau ${minutes(e.retryAfterSec)} phút.`;
    case 'offline':
    case 'timeout':
      return 'Chưa kết nối được. Bấm Gửi mã lại sau ít phút.';
    default:
      return common(e) ?? SERVICE_BUSY;
  }
}

/** B3b and B4: choosing a new password. `previous` names what it must differ from. */
export function passwordError(e: IdentityError, previous: string): string {
  if (e.code === 'weak_password') {
    if (e.rule === 'min_length') return 'Mật khẩu cần ít nhất 6 ký tự.';
    if (e.rule === 'same_as_current') return `Mật khẩu mới phải khác ${previous}.`;
    return 'Mật khẩu này quá dễ đoán. Hãy chọn mật khẩu khác.';
  }
  return '';
}

export function resetError(e: IdentityError): string {
  const password = passwordError(e, 'mật khẩu hiện tại');
  if (password) return password;
  switch (e.code) {
    case 'code_invalid':
      return 'Mã chưa đúng hoặc đã hết hạn. Hãy dùng mã trong thư mới nhất, hoặc bấm Gửi mã mới.';
    case 'rate_limited':
      return `Bạn đã thử nhiều lần. Hãy chờ ${minutes(e.retryAfterSec)} phút rồi thử lại.`;
    case 'offline':
    case 'timeout':
      return 'Chưa kết nối được. Mã và mật khẩu bạn gõ vẫn còn, bấm lại sau ít phút.';
    default:
      return common(e) ?? SERVICE_BUSY;
  }
}

export function changeError(e: IdentityError): string {
  const password = passwordError(e, 'mật khẩu tạm');
  if (password) return password;
  if (e.code === 'change_expired') return 'Đã quá 10 phút. Đăng nhập lại bằng mật khẩu tạm.';
  return common(e) ?? SERVICE_BUSY;
}

export const EXPIRED_STRIP = 'Phiên đăng nhập đã hết. Dự án của bạn vẫn an toàn.';
export const DISABLED_STRIP = `Tài khoản này đang bị khoá. Liên hệ ${SUPPORT}.`;
