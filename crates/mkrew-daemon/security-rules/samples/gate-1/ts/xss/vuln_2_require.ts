const { format } = require('date-fns');

type Toast = { title: string; detail: string };

function toastFromAddress(search: string): Toast | null {
  const params = new URLSearchParams(search);
  const title = params.get('notice');
  if (!title) return null;
  return { title, detail: format(new Date(), 'HH:mm') };
}

function showToast({ title, detail }: Toast): void {
  const host = document.getElementById('toasts') as HTMLElement;
  host.insertAdjacentHTML(
    'beforeend',
    `<div class="toast"><b>${title}</b><small>${detail}</small></div>`,
  );
}

const toast = toastFromAddress(window.location.search);
if (toast) showToast(toast);
