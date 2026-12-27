const ALLOWED_HOSTS = new Set(["images.example.com", "cdn.example.com"]);

export async function GET(request: Request) {
  const raw = new URL(request.url).searchParams.get("u") ?? "";
  let target: URL;
  try {
    target = new URL(raw);
  } catch {
    return new Response("bad", { status: 400 });
  }
  if (target.protocol !== "https:" || !ALLOWED_HOSTS.has(target.hostname)) return new Response("no", { status: 403 });
  return fetch(target);
}
