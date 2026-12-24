// The "Save changes?" box the shell draws in the editor window (see unsaved_question.rs, which
// calls this function with { question, otherAccount }). Saving is the editor's own
// `window.__thingblockHost.save()`; only its "saved" lets the window go. Every answer carries the
// number of the question, so a late one closes nothing.
(function (ask) {
  'use strict';
  var question = ask.question;
  var current = window.__thingeduUnsaved;
  if (current && current.question === question && current.attached()) return;
  if (current) current.remove(current.question);

  var en = false;
  try {
    en = window.localStorage.getItem('thingblock.locale') === 'en';
  } catch (e) {
    en = false;
  }
  var words = en
    ? {
        title: 'Save changes?',
        other: 'The open project belongs to the previous account.',
        discard: 'Don’t save',
        stay: 'Cancel',
        save: 'Save',
        saving: 'Saving…',
      }
    : {
        title: 'Lưu thay đổi?',
        other: 'Bài đang mở là của tài khoản đăng nhập trước.',
        discard: 'Không lưu',
        stay: 'Huỷ',
        save: 'Lưu',
        saving: 'Đang lưu…',
      };

  var done = false;
  var answer = function (value) {
    window.__TAURI_INTERNALS__.invoke('editor_close_answer', { question: question, answer: value });
  };

  var make = function (tag, style, text) {
    var element = document.createElement(tag);
    Object.assign(element.style, style || {});
    if (text) element.textContent = text;
    return element;
  };

  // The dialog itself covers the window: the page behind cannot be clicked.
  var box = make('dialog', {
    position: 'fixed',
    inset: '0',
    width: '100vw',
    height: '100vh',
    maxWidth: '100vw',
    maxHeight: '100vh',
    margin: '0',
    padding: '0',
    border: '0',
    background: 'rgba(15, 23, 42, 0.45)',
    zIndex: '2147483600',
    fontFamily: '-apple-system, "Segoe UI", Roboto, sans-serif',
  });
  box.setAttribute('data-thingedu', 'unsaved');
  box.setAttribute('role', 'alertdialog');
  box.setAttribute('aria-modal', 'true');
  box.setAttribute('aria-label', words.title);

  var card = make('div', {
    position: 'absolute',
    top: '50%',
    left: '50%',
    transform: 'translate(-50%, -50%)',
    width: '400px',
    boxSizing: 'border-box',
    padding: '20px',
    borderRadius: '14px',
    background: '#fff',
    color: '#1b2430',
    boxShadow: '0 20px 50px rgba(15, 23, 42, 0.3)',
  });
  card.appendChild(make('h2', { margin: '0 0 6px', fontSize: '18px' }, words.title));

  var named = /^(.+?) — ThingBlock/.exec(document.title);
  var note = ask.otherAccount ? words.other : named ? '«' + named[1] + '»' : '';
  if (note) {
    card.appendChild(
      make('p', { margin: '0', fontSize: '13px', color: '#5b6675', overflowWrap: 'anywhere' }, note),
    );
  }
  var status = make('p', { margin: '8px 0 0', fontSize: '13px', color: '#5b6675', minHeight: '18px' });
  status.setAttribute('role', 'status');
  card.appendChild(status);

  var row = make('div', { display: 'flex', alignItems: 'center', gap: '8px', marginTop: '12px' });
  var button = function (act, style) {
    var element = make(
      'button',
      Object.assign(
        {
          padding: '8px 16px',
          borderRadius: '8px',
          border: '1px solid transparent',
          background: 'transparent',
          fontFamily: 'inherit',
          fontSize: '14px',
          fontWeight: '600',
          cursor: 'pointer',
        },
        style,
      ),
      words[act],
    );
    element.type = 'button';
    element.setAttribute('data-act', act);
    row.appendChild(element);
    return element;
  };
  var discard = button('discard', { color: '#c0362c', marginRight: 'auto' });
  var stay = button('stay', { color: '#1b2430', borderColor: '#d5dbe6' });
  var host = window.__thingblockHost;
  var save =
    host && typeof host.save === 'function'
      ? button('save', { color: '#fff', background: '#1e5fd9' })
      : null;
  card.appendChild(row);
  box.appendChild(card);

  var remove = function () {
    done = true;
    window.removeEventListener('keydown', keys, true);
    window.removeEventListener('keypress', keys, true);
    window.removeEventListener('keyup', keys, true);
    if (box.open && box.close) box.close();
    box.remove();
  };

  var finish = function (value) {
    if (done) return;
    remove();
    answer(value);
  };

  // A dialog of the editor itself (where to save, the name of the project).
  var editorDialog = function () {
    return Array.prototype.find.call(document.querySelectorAll('dialog[open]'), function (other) {
      return other !== box;
    });
  };

  // Keys stop here, so that nothing behind the box hears them (Ctrl+S, Delete). Keys of the
  // editor's own dialog go through: the project's name is typed there.
  var keys = function (event) {
    var target = event.target;
    var dialog = target && target.closest ? target.closest('dialog') : null;
    if (dialog && dialog !== box) return;
    event.stopPropagation();
    var key = String(event.key).toLowerCase();
    if ((event.metaKey || event.ctrlKey) && key === 's') event.preventDefault();
    if (key === 'escape') {
      event.preventDefault();
      // While the box is out of the way, Esc is for the editor's dialog.
      if (event.type === 'keydown' && !box.hidden) finish('stay');
    }
  };

  discard.addEventListener('click', function () {
    finish('discard');
  });
  stay.addEventListener('click', function () {
    finish('stay');
  });
  if (save) {
    save.addEventListener('click', function () {
      save.disabled = true;
      discard.disabled = true;
      status.textContent = words.saving;
      // A dialog that is already open would lie under this one and be out of reach.
      if (editorDialog()) {
        box.hidden = true;
        box.style.display = 'none';
        if (box.close) box.close();
        else box.removeAttribute('open');
      } else {
        stay.focus();
      }
      var saved = function (outcome) {
        finish(outcome === 'saved' ? 'saved' : 'stay');
      };
      try {
        Promise.resolve(window.__thingblockHost.save()).then(saved, saved);
      } catch (e) {
        finish('stay');
      }
    });
  }
  box.addEventListener('cancel', function (event) {
    event.preventDefault();
    finish('stay');
  });
  box.addEventListener('close', function () {
    if (!box.hidden) finish('stay');
  });

  window.addEventListener('keydown', keys, true);
  window.addEventListener('keypress', keys, true);
  window.addEventListener('keyup', keys, true);
  document.body.appendChild(box);
  if (box.showModal) box.showModal();
  else box.setAttribute('open', '');
  (save || stay).focus();

  window.__thingeduUnsaved = {
    question: question,
    attached: function () {
      return !done && box.isConnected;
    },
    ping: function (asked) {
      if (asked === question && !done && box.isConnected) answer('alive');
    },
    remove: function (asked) {
      if (asked === question && !done) remove();
    },
  };
  answer('shown');
})
