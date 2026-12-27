import { writeFile, mkdir } from "fs/promises";
import { join } from "path";
import { NextRequest, NextResponse } from "next/server";

export async function POST(request: NextRequest) {
  const data = await request.formData();
  const file = data.get("file") as File | null;
  if (!file) return NextResponse.json({ success: false }, { status: 400 });
  if (!file.type.startsWith("image/")) return NextResponse.json({ success: false }, { status: 415 });
  const dir = join(process.cwd(), "public/uploads");
  await mkdir(dir, { recursive: true });
  await writeFile(join(dir, `${Date.now()}-${file.name}`), Buffer.from(await file.arrayBuffer()));
  return NextResponse.json({ success: true });
}
