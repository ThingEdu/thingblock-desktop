import { t, type Key } from '../i18n';
import type { IdentityError } from './identity';

/** Vocabulary follows the Thing Notebook v2 glossary: "mentor", "mã trong email", "mã 6 ký tự". */
export const minutes = (seconds?: number | null) => Math.max(1, Math.ceil((seconds ?? 0) / 60));

/** Failures that mean the same on every screen. */
function common(e: IdentityError): string | null {
  const keys: Record<string, Key> = {
    offline: 'login.err.offline',
    timeout: 'login.err.timeout',
    not_configured: 'login.err.notConfigured',
    busy: 'login.err.busy',
    account_disabled: 'login.err.disabled',
    account_support: 'login.err.support',
    email_registered: 'login.err.emailRegistered',
    email_not_verified: 'login.err.emailNotVerified',
    // A refusal this build does not know: not the server being busy.
    unknown: 'login.err.other',
  };
  const key = keys[e.code];
  return key ? t(key) : null;
}

const busy = () => t('login.err.busy');

/** B1: sign-in. `hasAt` is whether the person typed an email (adult) or a student login. */
export function loginError(e: IdentityError, hasAt: boolean): string {
  switch (e.code) {
    case 'invalid_credentials':
      return hasAt ? t('login.err.wrongEmail') : t('login.err.wrongId');
    case 'locked':
      return t(hasAt ? 'login.err.locked' : 'login.err.lockedStudent', { n: minutes(e.retryAfterSec) });
    case 'rate_limited':
      return t('login.err.rateLimited', { n: minutes(e.retryAfterSec) });
    default:
      return common(e) ?? busy();
  }
}

/** B2: the code from the mail. */
export function codeError(e: IdentityError): string {
  switch (e.code) {
    case 'code_short':
      return t('code.short');
    case 'code_invalid':
      return t('err.codeInvalid');
    case 'rate_limited':
      return t(e.retryAfterSec && e.scope === 'email' ? 'err.codeLimitEmail' : 'login.err.rateLimited', {
        n: minutes(e.retryAfterSec),
      });
    case 'offline':
    case 'timeout':
      return t('err.codeOffline');
    default:
      return common(e) ?? busy();
  }
}

/** B3a: asking for the reset code. */
export function forgotError(e: IdentityError): string {
  switch (e.code) {
    case 'validation':
      return t('err.emailShape');
    case 'rate_limited':
      return t('err.forgotLimit', { n: minutes(e.retryAfterSec) });
    case 'offline':
    case 'timeout':
      return t('err.forgotOffline');
    default:
      return common(e) ?? busy();
  }
}

/** B3b and B4: choosing a new password. `same` names what it must differ from. */
function passwordError(e: IdentityError, same: Key): string | null {
  if (e.code !== 'weak_password') return null;
  if (e.rule === 'min_length') return t('err.weakShort');
  if (e.rule === 'same_as_current') return t(same);
  return t('err.weakCommon');
}

export function resetError(e: IdentityError): string {
  const password = passwordError(e, 'err.weakSameCurrent');
  if (password) return password;
  switch (e.code) {
    case 'code_short':
      return t('code.short');
    case 'code_invalid':
      return t('err.codeInvalid');
    case 'rate_limited':
      return t('login.err.rateLimited', { n: minutes(e.retryAfterSec) });
    case 'offline':
    case 'timeout':
      return t('err.resetOffline');
    default:
      return common(e) ?? busy();
  }
}

export function changeError(e: IdentityError): string {
  const password = passwordError(e, 'err.weakSameTemp');
  if (password) return password;
  if (e.code === 'change_expired') return t('notice.changeExpired');
  return common(e) ?? busy();
}
