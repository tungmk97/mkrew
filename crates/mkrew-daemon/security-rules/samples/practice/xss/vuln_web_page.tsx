export default async function Page({ searchParams }: { searchParams: Promise<{ q: string }> }) {
  const { q } = await searchParams;
  return <p dangerouslySetInnerHTML={{ __html: q }} />;
}
