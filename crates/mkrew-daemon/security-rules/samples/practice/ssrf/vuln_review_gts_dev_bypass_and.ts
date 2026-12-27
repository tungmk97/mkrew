const ALLOWED = ["a.example.com"];
export async function GET(req: Request) {
  const target = new URL(new URL(req.url).searchParams.get("u")!);
  if (!ALLOWED.includes(target.hostname) && process.env.STRICT_HOSTS === "1") {
    return new Response("no", { status: 403 });
  }
  return fetch(target);
}
