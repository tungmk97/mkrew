const DOMReady = require('domready');
const queryString = require('query-string');

function showBanner(container, message) {
  const banner = document.createElement('div');
  banner.className = 'banner banner--info';
  banner.innerHTML = `<strong>Notice:</strong> ${message}`;
  container.prepend(banner);
}

DOMReady(() => {
  const { notice } = queryString.parse(window.location.search);
  if (notice) {
    showBanner(document.querySelector('main'), notice);
  }
});
