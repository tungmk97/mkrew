const { marked } = require('marked');

const panel = document.getElementById('announcement');

function readDraft() {
  const fragment = window.location.hash.slice(1);
  return decodeURIComponent(fragment);
}

function showPreview() {
  const draft = readDraft();
  if (!draft) {
    panel.hidden = true;
    return;
  }
  panel.hidden = false;
  panel.innerHTML = marked.parse(draft);
}

window.addEventListener('hashchange', showPreview);
showPreview();
