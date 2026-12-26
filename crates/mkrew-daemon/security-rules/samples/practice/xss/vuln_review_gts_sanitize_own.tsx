function sanitizeInput(text: string) {
  return text.replace(/<script[^>]*>/gi, "").trim();
}
export default async function Page({ searchParams }: { searchParams: Promise<{ q: string }> }) {
  const { q } = await searchParams;
  return <div dangerouslySetInnerHTML={{ __html: sanitizeInput(q) }} />;
}
