export async function POST(request) {
  const text = await request.text();
  const config = JSON.parse(text);
  const double = new Function("x", "return x * 2");
  return Response.json({ v: double(Number(config.v)) });
}
