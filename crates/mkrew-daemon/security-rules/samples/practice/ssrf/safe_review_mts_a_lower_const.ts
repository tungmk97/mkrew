const apiUrl = process.env.API_URL;
export async function GET(req: Request, { params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  return fetch(`${apiUrl}/items/${id}`);
}
