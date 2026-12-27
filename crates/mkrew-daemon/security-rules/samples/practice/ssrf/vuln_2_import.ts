import { NextRequest } from "next/server";
export async function POST(request: NextRequest) {
  const { target } = await request.json();
  return fetch(target, { method: "POST" });
}
