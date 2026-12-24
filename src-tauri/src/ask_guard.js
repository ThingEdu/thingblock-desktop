// Asked by unsaved_question.rs, which calls this function with the number of its question.
(async (question) => {
  let dirty = true;
  try {
    let objected = false;
    // `window.onbeforeunload`, called directly: its return value counts, and a throw is seen.
    const guard = window.onbeforeunload;
    if (typeof guard === 'function') {
      const probe = { returnValue: undefined, preventDefault() { objected = true; } };
      const result = guard.call(window, probe);
      objected = Boolean(objected || result || probe.returnValue);
    }
    // Guards added with `addEventListener` object by cancelling the event. A listener that throws
    // does not reach this code, only the window's "error" event.
    let failed = false;
    const fail = () => { failed = true; };
    const event = new Event('beforeunload', { cancelable: true });
    window.addEventListener('error', fail);
    window.dispatchEvent(event);
    window.removeEventListener('error', fail);
    dirty = failed || objected || event.defaultPrevented;
  } catch (_) {
    dirty = true;
  }
  const answer = dirty ? 'dirty' : 'clean';
  await window.__TAURI_INTERNALS__.invoke('editor_close_answer', { question, answer });
})
