import { spawn } from "node:child_process";
import { z } from "zod";

const Body = z.object({
  link: z.string().url().max(500),
  size: z.coerce.number().int().min(1).max(20),
});

export async function POST(req: Request): Promise<Response> {
  const { link, size } = Body.parse(await req.json());
  if (!link.startsWith("https://")) {
    return Response.json({ error: "https only" }, { status: 400 });
  }
  const child = spawn("sh", ["-c", `qrencode -s ${size} -o - "${link}"`]);
  const chunks: Buffer[] = [];
  for await (const chunk of child.stdout) {
    chunks.push(chunk as Buffer);
  }
  return new Response(Buffer.concat(chunks), {
    headers: { "Content-Type": "image/png" },
  });
}
