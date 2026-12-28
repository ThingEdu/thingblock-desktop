import { getVersion } from '@tauri-apps/api/app';
import { useEffect, useState } from 'react';

import { setLang, t, useLang } from '../i18n';
import { Avatar, ChipGroup, Dialog, Icon, IconBox, ScreenBody, SettingCard, useEscape } from '../ui';
import { LANGUAGES } from '../languages';
import { stopRobots } from '../remote/session';
import { identity, type IdentityState } from './identity';

export function displayName(state: IdentityState): string {
  return state.displayName?.trim() || (state.kind === 'student' ? t('account.student') : t('account.you'));
}

interface Props {
  state: IdentityState;
  /** Esc; the sidebar is the other way out. */
  onBack: () => void;
  onSignedOut: () => void;
}

/** Who is signed in, the language, the version, and the one place to sign out. */
export function AccountScreen({ state, onBack, onSignedOut }: Props) {
  const lang = useLang();
  const [confirming, setConfirming] = useState(false);
  const [version, setVersion] = useState('');
  useEscape(onBack);
  useEffect(() => {
    let alive = true;
    getVersion()
      // People read the release number; the full preview string stays in the bundle's Info.plist.
      .then((v) => alive && setVersion(v.split('-')[0]))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);

  // With a programming window open, its own unsaved-work question comes first; staying there
  // keeps the person signed in.
  const signOut = async () => {
    try {
      await stopRobots();
      // Always asked: the shell answers at once when there is no programming window.
      if (!(await identity.closeEditorForSignOut())) return;
      await identity.logout();
      onSignedOut();
    } finally {
      setConfirming(false);
    }
  };

  const name = displayName(state);
  return (
    <>
      <ScreenBody>
        <div className="te-account">
          <h1>{t('account.label')}</h1>
          <SettingCard lead={<Avatar name={name} />} title={name} detail={state.email ?? undefined} />
          <SettingCard
            lead={<IconBox icon="globe" tone="teal" />}
            title={t('account.language')}
            trailing={<ChipGroup label={t('account.language')} options={LANGUAGES} value={lang} onChange={setLang} />}
          />
          <SettingCard lead={<IconBox icon="info" />} title={t('account.version')} trailing={version} />
          <SettingCard
            lead={<IconBox icon="logout" tone="purple" />}
            title={t('account.logout')}
            trailing={<Icon name="arrow" size={18} />}
            onPress={() => setConfirming(true)}
          />
          {!state.remembered && state.state === 'signed_in' && (
            <p className="te-note te-note-center">{t('account.keychainDenied')}</p>
          )}
        </div>
      </ScreenBody>
      <Dialog
        open={confirming}
        title={t('account.logoutConfirm.title')}
        onClose={() => setConfirming(false)}
        actions={[
          { label: t('login.cancel'), onPress: () => setConfirming(false) },
          { label: t('account.logout'), onPress: signOut },
        ]}
      />
    </>
  );
}
