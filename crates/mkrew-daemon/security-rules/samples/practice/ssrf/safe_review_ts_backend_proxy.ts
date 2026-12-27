import { NextRequest } from "next/server";
const backendUrl = process.env.BACKEND_URL ?? "http://localhost:8000";

export async function GET(request: NextRequest, { params }: { params: Promise<{ path: string[] }> }) {
  const { path } = await params;
  const res = await fetch(`${backendUrl}/api/${path.join("/")}?${request.nextUrl.searchParams}`);
  return new Response(res.body, { status: res.status });
}
