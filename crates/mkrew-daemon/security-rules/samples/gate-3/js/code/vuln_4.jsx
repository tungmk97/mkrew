import ejs from 'ejs';

const DEFAULT_GREETING = 'Hello <%= name %>, welcome back.';

export default async function PreviewPage({ searchParams }) {
  const { template = DEFAULT_GREETING, name = 'friend' } = await searchParams;
  const preview = ejs.render(template, { name });

  return (
    <article>
      <h2>Email preview</h2>
      <pre>{preview}</pre>
    </article>
  );
}
