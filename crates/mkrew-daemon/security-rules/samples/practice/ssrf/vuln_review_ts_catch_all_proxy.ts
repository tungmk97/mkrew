import { NextRequest } from "next/server";

export async function POST(request: NextRequest) {
  const { endpoint, body } = await request.json();
  const res = await fetch(endpoint, { method: "POST", body: JSON.stringify(body) });
  return new Response(await res.text(), { status: res.status });
}
