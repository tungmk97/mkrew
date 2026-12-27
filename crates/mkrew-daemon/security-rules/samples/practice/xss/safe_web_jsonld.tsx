export default async function Page({ params }: { params: Promise<{ t: string }> }) {
  const { t } = await params;
  return <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify({ t }).replace(/</g, "\\u003c") }} />;
}
