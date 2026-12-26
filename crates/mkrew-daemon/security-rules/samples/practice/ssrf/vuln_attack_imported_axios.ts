import { NextRequest, NextResponse } from "next/server";
import { api } from "@/lib/axios"; // axios.create with service token

export async function GET(request: NextRequest) {
  const path = request.nextUrl.searchParams.get("path")!;
  const { data } = await api.get(path);
  return NextResponse.json(data);
}
