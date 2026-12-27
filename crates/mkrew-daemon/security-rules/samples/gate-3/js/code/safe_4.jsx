import ejs from 'ejs';

const GREETING = ejs.compile('Hello <%= name %>, your plan is <%= plan %>.');

export default async function PreviewPage({ searchParams }) {
  const { name = 'friend', plan = 'free' } = await searchParams;
  const preview = GREETING({ name: String(name), plan: String(plan) });

  return (
    <article>
      <h2>Email preview</h2>
      <p>{preview}</p>
    </article>
  );
}
