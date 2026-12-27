import { rm } from "node:fs/promises";
import path from "node:path";
import { NextResponse } from "next/server";
import { db } from "@/lib/db";

type Context = { params: Promise<{ id: string }> };

export async function DELETE(_request: Request, context: Context) {
  const { id } = await context.params;
  const record = await db.attachment.findUnique({ where: { id } });
  if (!record) {
    return NextResponse.json({ error: "not found" }, { status: 404 });
  }
  await rm(path.join("/data/attachments", record.id), { force: true });
  await db.attachment.delete({ where: { id: record.id } });
  return NextResponse.json({ removed: true });
}
