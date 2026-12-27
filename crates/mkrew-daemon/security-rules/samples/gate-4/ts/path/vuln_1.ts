import { readFile } from "node:fs/promises";
import path from "node:path";
import { NextRequest, NextResponse } from "next/server";

const INVOICE_DIR = path.join(process.cwd(), "storage", "invoices");

export async function GET(request: NextRequest) {
  const name = request.nextUrl.searchParams.get("file");
  if (!name) {
    return new NextResponse("Missing file", { status: 400 });
  }
  const data = await readFile(path.join(INVOICE_DIR, name));
  return new NextResponse(new Uint8Array(data), {
    headers: { "Content-Type": "application/pdf" },
  });
}
