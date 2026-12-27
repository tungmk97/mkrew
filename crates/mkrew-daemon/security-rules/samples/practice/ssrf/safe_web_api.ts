export async function GET(req: Request, { params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const r = await fetch(`${process.env.API_URL}/items/${id}`);
  return Response.json(await r.json());
}
