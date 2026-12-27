import { spawn } from "node:child_process";
import { NextResponse } from "next/server";
import { z } from "zod";

const bodySchema = z.object({ pages: z.coerce.number().int().min(1).max(500) });

export async function POST(request: Request) {
  const { pages } = bodySchema.parse(await request.json());
  const exitCode = await new Promise<number | null>((resolve, reject) => {
    const child = spawn("gs", [
      "-dBATCH",
      "-dNOPAUSE",
      "-sDEVICE=pdfwrite",
      `-dLastPage=${pages}`,
      "-sOutputFile=/tmp/preview.pdf",
      "/srv/docs/catalog.pdf",
    ]);
    child.on("error", reject);
    child.on("close", resolve);
  });
  return NextResponse.json({ ok: exitCode === 0 });
}
