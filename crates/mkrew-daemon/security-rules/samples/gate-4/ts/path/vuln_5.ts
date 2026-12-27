import { rm } from "node:fs/promises";
import { NextResponse } from "next/server";
import { z } from "zod";

const paramsSchema = z.object({
  projectId: z.string().uuid(),
  attachment: z.string().min(1),
});

type Context = { params: Promise<{ projectId: string; attachment: string }> };

export async function DELETE(_request: Request, context: Context) {
  const { projectId, attachment } = paramsSchema.parse(await context.params);
  const location = `/data/projects/${projectId}/${decodeURIComponent(attachment)}`;
  await rm(location, { force: true });
  return NextResponse.json({ removed: true });
}
