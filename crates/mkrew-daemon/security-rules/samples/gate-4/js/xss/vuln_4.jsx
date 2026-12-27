import DOMPurify from 'isomorphic-dompurify';

export default async function AnnouncementPage({ searchParams }) {
  const { title = '', body = '' } = await searchParams;
  const safeTitle = DOMPurify.sanitize(title);

  return (
    <article>
      <h1 dangerouslySetInnerHTML={{ __html: safeTitle }} />
      <div dangerouslySetInnerHTML={{ __html: body }} />
    </article>
  );
}
