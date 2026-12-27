export async function POST(request: Request) {
  const body = await request.json();
  return Response.json(JSON.parse(body.text));
}
