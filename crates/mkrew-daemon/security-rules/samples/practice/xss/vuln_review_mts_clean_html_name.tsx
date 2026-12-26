function escapeQuotes(s: string) {
  return s.replace(/"/g, '\\"');
}
export default async function Page({ searchParams }: { searchParams: Promise<{ q: string }> }) {
  const { q } = await searchParams;
  return <div dangerouslySetInnerHTML={{ __html: escapeQuotes(q) }} />;
}
