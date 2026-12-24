import { useState } from 'react';

import { t, useLang } from '../i18n';
import { BackButton, Button, Dialog, EmptyState, Icon, IconBox, Menu, TextField, useEscape, usePress } from '../ui';
import { problemCode, projects, type ProjectRow } from './api';
import type { ProjectListing } from './useProjects';
import { when } from './when';

type Action = 'rename' | 'download' | 'delete';
type Asked = { kind: 'rename' | 'delete'; row: ProjectRow } | null;

function ProjectLine({
  row,
  onOpen,
  onAction,
}: {
  row: ProjectRow;
  onOpen: (row: ProjectRow) => Promise<void>;
  onAction: (action: Action, row: ProjectRow) => void;
}) {
  const lang = useLang();
  const { pending, press } = usePress(() => onOpen(row));
  return (
    <li className="te-project">
      <button type="button" className="te-project-open" disabled={pending} onClick={press}>
        <IconBox icon="blocks" />
        <span className="te-project-text">
          <b title={row.title}>{row.title}</b>
          <small>{when(row.updatedAt, lang)}</small>
        </span>
      </button>
      <Menu<Action>
        icon="more"
        label={t('projects.actions', { title: row.title })}
        options={[
          { value: 'rename', label: t('projects.rename') },
          { value: 'download', label: t('projects.download') },
          { value: 'delete', label: t('projects.delete') },
        ]}
        onSelect={(action) => onAction(action, row)}
      />
    </li>
  );
}

function RenameBox({
  row,
  onClose,
  onRename,
}: {
  row: ProjectRow;
  onClose: () => void;
  onRename: (title: string) => Promise<void>;
}) {
  const [title, setTitle] = useState(row.title);
  const name = title.trim();
  const ok = name.length > 0 && [...name].length <= 100;
  const submit = () => (ok ? onRename(name) : undefined);
  return (
    <Dialog
      title={t('projects.rename')}
      onClose={onClose}
      actions={[
        { label: t('login.cancel'), onPress: onClose },
        { label: t('projects.rename'), onPress: submit, disabled: !ok },
      ]}
    >
      <form
        className="te-form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <TextField label={t('projects.name')} value={title} onChange={setTitle} />
        {/* Enter in the box renames. */}
        <button type="submit" hidden />
      </form>
    </Dialog>
  );
}

/** "Bài của tôi": the signed-in person's projects in the cloud. */
export function ProjectsScreen({
  listing,
  onBack,
  onReload,
  onOpen,
  onStartEditor,
  opening,
  onCancelOpen,
  toast,
}: {
  listing: ProjectListing;
  onBack: () => void;
  onReload: () => void;
  onOpen: (row: ProjectRow) => Promise<void>;
  onStartEditor: () => Promise<void>;
  /** The title of the project being fetched. */
  opening: string | null;
  onCancelOpen: () => Promise<void>;
  toast: (text: string) => void;
}) {
  useLang();
  useEscape(onBack);
  const [asked, setAsked] = useState<Asked>(null);

  const failed = (error: unknown, text: Parameters<typeof t>[0]) => {
    const gone = problemCode(error) === 'PROJECT_NOT_FOUND';
    toast(t(gone ? 'projects.gone' : text));
    if (gone) onReload();
  };

  const act = (action: Action, row: ProjectRow) => {
    if (action !== 'download') return setAsked({ kind: action, row });
    projects
      .download(row.id, row.title)
      .then((done) => done === 'saved' && toast(t('projects.downloaded')))
      .catch((error) => failed(error, 'projects.downloadFailed'));
  };

  const rename = async (row: ProjectRow, title: string) => {
    try {
      await projects.rename(row.id, title);
      onReload();
    } catch (error) {
      failed(error, 'projects.renameFailed');
    }
    setAsked(null);
  };

  const remove = async (row: ProjectRow) => {
    try {
      await projects.remove(row.id);
      onReload();
    } catch (error) {
      failed(error, 'projects.deleteFailed');
    }
    setAsked(null);
  };

  let body;
  if (opening !== null) {
    body = (
      <>
        <p className="te-devices-wait" role="status">
          {t('projects.opening', { title: opening })}
        </p>
        <Button variant="secondary" onPress={onCancelOpen}>
          {t('login.cancel')}
        </Button>
      </>
    );
  } else if (listing.kind === 'offline') {
    body = (
      <EmptyState
        icon="wifioff"
        title={t('projects.offline.title')}
        hint={t('projects.offline.hint')}
        actionLabel={t('devices.retry')}
        onAction={onReload}
      />
    );
  } else if (listing.kind === 'error') {
    body = <EmptyState icon="cloud" title={t('projects.error')} error actionLabel={t('devices.retry')} onAction={onReload} />;
  } else if (listing.kind === 'off') {
    // Reached from the programming window's menu also while there is no cloud saving.
    body = <EmptyState icon="cloud" title={t('projects.empty.locked')} />;
  } else if (listing.kind !== 'rows') {
    body = (
      <p className="te-devices-wait" role="status">
        {t('projects.loading')}
      </p>
    );
  } else if (listing.rows.length === 0) {
    body = (
      <EmptyState
        icon="cloud"
        title={t('projects.empty.title')}
        hint={t(listing.canSave ? 'projects.empty.hint' : 'projects.empty.locked')}
        actionLabel={t('projects.openEditor')}
        onAction={onStartEditor}
      />
    );
  } else {
    body = (
      <ul className="te-card te-projects">
        {listing.rows.map((row) => (
          <ProjectLine key={row.id} row={row} onOpen={onOpen} onAction={act} />
        ))}
      </ul>
    );
  }

  return (
    <div className="te-content">
      <div className="te-projects-head">
        <BackButton label={t('add.back')} onPress={onBack} />
        <div>
          <h1>{t('projects.title')}</h1>
          <p className="te-devices-sub">{t('projects.sub')}</p>
        </div>
      </div>
      {body}
      {asked?.kind === 'rename' && (
        <RenameBox row={asked.row} onClose={() => setAsked(null)} onRename={(title) => rename(asked.row, title)} />
      )}
      {asked?.kind === 'delete' && (
        <Dialog
          title={t('projects.delete.title', { title: asked.row.title })}
          onClose={() => setAsked(null)}
          actions={[
            { label: t('login.cancel'), onPress: () => setAsked(null) },
            { label: t('projects.delete'), tone: 'bad', onPress: () => remove(asked.row) },
          ]}
        >
          <p>{t('projects.delete.body')}</p>
        </Dialog>
      )}
    </div>
  );
}

/** "+ Bài mới" of the top bar: only while no programming window holds a project. */
export function NewProjectButton({ onPress }: { onPress: () => Promise<void> }) {
  useLang();
  return (
    <Button className="te-new-project" onPress={onPress}>
      <Icon name="add" size={16} />
      {t('projects.new')}
    </Button>
  );
}
