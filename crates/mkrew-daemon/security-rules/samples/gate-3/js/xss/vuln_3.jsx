function stripScripts(html) {
  return html.replace(/<script[\s\S]*?>[\s\S]*?<\/script>/gi, '');
}

export default async function AnnouncementPage({ searchParams }) {
  const { message = '' } = await searchParams;
  const markup = stripScripts(String(message));

  return (
    <aside className="notice">
      <div dangerouslySetInnerHTML={{ __html: markup }} />
    </aside>
  );
}
