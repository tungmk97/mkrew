const DOMPurify = require('dompurify');
const { marked } = require('marked');

function sharedNote(): string {
  return new URL(window.location.href).searchParams.get('note') ?? '';
}

function renderNote(target: HTMLElement, markdown: string): void {
  const html = marked.parse(markdown, { async: false }) as string;
  target.innerHTML = DOMPurify.sanitize(html);
}

const container = document.querySelector<HTMLElement>('#note');
if (container) {
  renderNote(container, sharedNote());
}
