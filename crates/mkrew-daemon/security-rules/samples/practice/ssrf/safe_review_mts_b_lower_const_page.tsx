export default async function Page({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const baseUrl = process.env.API_URL;
  const r = await fetch(`${baseUrl}/items/${id}`);
  return <p>{(await r.json()).name}</p>;
}
