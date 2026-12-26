export default async function Page({ searchParams }: { searchParams: Promise<{ q?: string }> }) {
  const { q = "" } = await searchParams;
  return <div dangerouslySetInnerHTML={{ __html: `Showing results for <b>${q}</b>` }} />;
}
