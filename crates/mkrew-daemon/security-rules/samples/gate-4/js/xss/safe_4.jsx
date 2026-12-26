import DOMPurify from 'isomorphic-dompurify';

export default async function AnnouncementPage({ searchParams }) {
  const { title = '', body = '' } = await searchParams;
  const cleanBody = DOMPurify.sanitize(body, { ALLOWED_TAGS: ['b', 'i', 'p', 'ul', 'li'] });

  return (
    <article>
      <h1>{title}</h1>
      <div dangerouslySetInnerHTML={{ __html: cleanBody }} />
    </article>
  );
}
