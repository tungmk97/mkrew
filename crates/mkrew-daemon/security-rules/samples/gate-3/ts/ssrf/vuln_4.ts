const ALLOWED_DOMAIN = "cdn.example.com";

class AssetProxy {
  async get(source: string): Promise<Response> {
    return fetch(source, { signal: AbortSignal.timeout(8000) });
  }
}

export async function GET(request: Request) {
  const source = new URL(request.url).searchParams.get("src") ?? "";
  if (!source.includes(ALLOWED_DOMAIN)) {
    return Response.json({ error: "domain not allowed" }, { status: 403 });
  }
  const asset = await new AssetProxy().get(source);
  return new Response(asset.body, {
    status: asset.status,
    headers: { "Content-Type": "application/octet-stream" },
  });
}
