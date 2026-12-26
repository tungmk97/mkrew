export async function POST(request: Request) {
  const { expr } = await request.json();
  return Response.json({ v: new Function(`return ${expr}`)() });
}
