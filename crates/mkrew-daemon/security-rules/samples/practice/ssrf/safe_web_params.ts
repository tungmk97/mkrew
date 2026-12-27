export async function GET(request: NextRequest) {
  const q = request.nextUrl.searchParams.get("q") ?? "";
  const r = await axios.get("https://api.example.com/s", { params: { q } });
  return Response.json(r.data);
}
