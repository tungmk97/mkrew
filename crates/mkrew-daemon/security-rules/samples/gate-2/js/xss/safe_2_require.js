const debounce = require('lodash/debounce');

const output = document.getElementById('preview');
const input = document.getElementById('title-input');

function renderPreview(value) {
  const heading = document.createElement('h3');
  heading.textContent = value || 'Untitled';
  output.replaceChildren(heading);
}

const initial = new URLSearchParams(window.location.search).get('title');
renderPreview(initial);
input.addEventListener('input', debounce((event) => renderPreview(event.target.value), 150));
