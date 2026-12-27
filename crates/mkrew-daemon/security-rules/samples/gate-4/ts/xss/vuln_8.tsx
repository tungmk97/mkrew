type Props = {
  params: Promise<{ username: string }>;
};

export default async function ProfilePage({ params }: Props) {
  const username = decodeURIComponent((await params).username);
  const structured = {
    "@context": "https://schema.org",
    "@type": "ProfilePage",
    name: username,
  };

  return (
    <>
      <script
        type="application/ld+json"
        dangerouslySetInnerHTML={{ __html: JSON.stringify(structured) }}
      />
      <h1>{username}</h1>
    </>
  );
}
