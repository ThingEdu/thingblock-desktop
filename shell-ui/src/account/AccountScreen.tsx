import { getVersion } from '@tauri-apps/api/app';
import { useEffect, useState } from 'react';

import { setLang, t, useLang } from '../i18n';
import {
  AccountColumn,
  Avatar,
  Dialog,
  ListCard,
  NavBar,
  Profile,
  Row,
  ScreenBody,
  SegmentedControl,
  useEscape,
} from '../ui';
import { LANGUAGES } from '../languages';
import { identity, type IdentityState } from './identity';

export function displayName(state: IdentityState): string {
  return state.displayName?.trim() || (state.kind === 'student' ? t('account.student') : t('account.you'));
}

interface Props {
  state: IdentityState;
  editorOpen: boolean;
  onBack: () => void;
  onSignedOut: () => void;
}

/** Who is signed in, the language, the version, and the one place to sign out. */
export function AccountScreen({ state, editorOpen, onBack, onSignedOut }: Props) {
  const lang = useLang();
  const [confirming, setConfirming] = useState(false);
  const [version, setVersion] = useState('');
  useEscape(onBack);
  useEffect(() => {
    let alive = true;
    getVersion()
      .then((v) => alive && setVersion(v))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);

  // With a programming window open, its own unsaved-work question comes first; staying there
  // keeps the person signed in.
  const signOut = async () => {
    try {
      if (editorOpen && !(await identity.closeEditorForSignOut())) return;
      await identity.logout();
      onSignedOut();
    } finally {
      setConfirming(false);
    }
  };

  const name = displayName(state);
  return (
    <>
      <NavBar backLabel={t('common.back')} onBack={onBack} />
      <ScreenBody>
        <AccountColumn>
          <Profile avatar={<Avatar name={name} />} name={name} email={state.email ?? undefined} />
          <ListCard>
            <Row
              title={t('account.language')}
              trailing={
                <SegmentedControl label={t('account.language')} options={LANGUAGES} value={lang} onChange={setLang} />
              }
            />
            <Row title={t('account.version')} trailing={version} />
          </ListCard>
          <ListCard>
            <Row title={t('account.logout')} onPress={() => setConfirming(true)} />
          </ListCard>
          {!state.remembered && state.state === 'signed_in' && (
            <p className="te-note te-note-center">{t('account.keychainDenied')}</p>
          )}
        </AccountColumn>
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
