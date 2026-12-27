import { NextResponse } from "next/server";
import fs from "node:fs/promises";
export async function DELETE(
  req: Request,
  { params }: { params: { name: string } },
) {
  await fs.rm(`uploads/${params.name}`);
  return NextResponse.json({ ok: true });
}
