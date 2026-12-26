import { NextRequest, NextResponse } from "next/server";
import { prisma } from "@/lib/prisma";

export async function GET(req: NextRequest) {
  const q = req.nextUrl.searchParams.get("q") ?? "";
  const users = await prisma.$queryRawUnsafe(`SELECT id, name FROM "User" WHERE name ILIKE '%${q}%'`);
  return NextResponse.json(users);
}
