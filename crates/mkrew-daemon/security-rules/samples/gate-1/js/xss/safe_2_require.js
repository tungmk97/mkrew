const debounce = require('lodash/debounce');

const list = document.querySelector('#recent-searches');
const params = new URLSearchParams(window.location.search);

function appendTerm(term) {
  const item = document.createElement('li');
  item.className = 'recent-term';
  item.textContent = term;
  list.appendChild(item);
}

const render = debounce(() => {
  list.replaceChildren();
  params.getAll('term').forEach(appendTerm);
}, 100);

render();
