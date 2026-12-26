import DOMPurify from 'isomorphic-dompurify';

export default async function AnnouncementPage({ searchParams }) {
  const { message = '' } = await searchParams;
  const markup = DOMPurify.sanitize(String(message), {
    ALLOWED_TAGS: ['b', 'i', 'em', 'strong', 'br'],
    ALLOWED_ATTR: [],
  });

  return (
    <aside className="notice">
      <div dangerouslySetInnerHTML={{ __html: markup }} />
    </aside>
  );
}
