export async function GET(request: Request) {
  const n = new URL(request.url).searchParams.get("n");
  return new Response(`<h1>${n}</h1>`, { headers: { "Content-Type": "text/html" } });
}
