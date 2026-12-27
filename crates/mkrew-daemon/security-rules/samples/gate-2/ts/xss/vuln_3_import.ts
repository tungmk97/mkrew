import debounce from 'lodash/debounce';

class TagList {
  constructor(private readonly root: HTMLElement) {}

  render(tags: string[]): void {
    this.root.innerHTML = tags.map((tag) => `<li class="tag">${tag}</li>`).join('');
  }
}

const list = new TagList(document.querySelector<HTMLUListElement>('#tags')!);

const refresh = debounce(() => {
  const params = new URLSearchParams(window.location.hash.slice(1));
  list.render(params.getAll('tag'));
}, 100);

window.addEventListener('hashchange', refresh);
refresh();
