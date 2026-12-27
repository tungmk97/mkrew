import { readFile } from "node:fs/promises";
import path from "node:path";
import { NextRequest, NextResponse } from "next/server";

const INVOICE_DIR = path.join(process.cwd(), "storage", "invoices");

export async function GET(request: NextRequest) {
  const name = request.nextUrl.searchParams.get("file") ?? "";
  const target = path.resolve(INVOICE_DIR, name);
  if (!target.startsWith(INVOICE_DIR + path.sep)) {
    return new NextResponse("Invalid file", { status: 400 });
  }
  const data = await readFile(target);
  return new NextResponse(new Uint8Array(data), {
    headers: { "Content-Type": "application/pdf" },
  });
}
