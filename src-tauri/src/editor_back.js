window.__THINGEDU_SHELL__ = true; // first, so the editor page can tell it runs in the ThingEdu app
// Injected by the shell into the editor window (`initialization_script`): a small "back to the
// home screen" button, owned by the shell, no editor code involved. It sits in the empty part of
// the editor's blue menu bar, left of the Settings menu, and calls the one command the editor
// window has for it. The label follows the language shared through `thingblock.locale`. An editor
// that draws its own button says so with `data-thingedu-back="editor"` on <html>.
(function () {
  'use strict';
  var ID = 'thingedu-back-home';
  var KEY = 'thingblock.locale';

  function label() {
    var lang = null;
    try {
      lang = window.localStorage.getItem(KEY);
    } catch (e) {
      lang = null;
    }
    return lang === 'en' ? 'Home' : 'Màn chính';
  }

  function install() {
    if (document.getElementById(ID) || !document.body) return;
    if (document.documentElement.getAttribute('data-thingedu-back') === 'editor') return;
    var button = document.createElement('button');
    button.id = ID;
    button.type = 'button';
    button.setAttribute('data-thingedu', 'back-home');
    button.innerHTML =
      '<svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true" focusable="false">' +
      '<path fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" d="M3 11.5 12 4l9 7.5M6 10v10h12V10"/></svg>';
    var apply = function () {
      var text = label();
      button.setAttribute('aria-label', text);
      button.title = text;
    };
    apply();
    var s = button.style;
    s.position = 'fixed';
    s.top = '10px';
    s.right = '128px';
    s.width = '32px';
    s.height = '32px';
    s.padding = '0';
    s.display = 'flex';
    s.alignItems = 'center';
    s.justifyContent = 'center';
    s.border = '1px solid rgba(255,255,255,0.55)';
    s.borderRadius = '8px';
    s.background = 'rgba(255,255,255,0.18)';
    s.cursor = 'pointer';
    s.zIndex = '2147483000';
    button.addEventListener('mouseenter', function () {
      s.background = 'rgba(255,255,255,0.35)';
    });
    button.addEventListener('mouseleave', function () {
      s.background = 'rgba(255,255,255,0.18)';
    });
    button.addEventListener('click', function () {
      try {
        window.__TAURI_INTERNALS__.invoke('show_home_window');
      } catch (e) {
        // The shell is not there (the page opened in a browser): nothing to go back to.
      }
    });
    window.addEventListener('storage', function (event) {
      if (event.key === KEY || event.key === null) apply();
    });
    document.body.appendChild(button);
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', install);
  } else {
    install();
  }
})();
