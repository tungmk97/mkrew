import { NextRequest, NextResponse } from "next/server";
import { apiClient } from "@/lib/http";

export async function POST(request: NextRequest) {
  const { callback } = await request.json();
  await apiClient.post(callback, { done: true });
  return NextResponse.json({});
}
