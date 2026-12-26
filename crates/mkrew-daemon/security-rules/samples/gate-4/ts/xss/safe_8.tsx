type Props = {
  params: Promise<{ username: string }>;
};

function toJsonLd(value: object): string {
  return JSON.stringify(value).replace(/</g, "\\u003c");
}

export default async function ProfilePage({ params }: Props) {
  const username = decodeURIComponent((await params).username);
  const structured = { "@context": "https://schema.org", "@type": "ProfilePage", name: username };

  return (
    <>
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: toJsonLd(structured) }} />
      <h1>{username}</h1>
    </>
  );
}
