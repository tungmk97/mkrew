export default async function Page({ params }: { params: Promise<{ t: string }> }) {
  const { t } = await params;
  const ld = { name: t };
  return <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(ld) }} />;
}
