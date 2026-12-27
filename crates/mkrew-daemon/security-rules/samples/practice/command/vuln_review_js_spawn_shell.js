import { spawn } from "child_process";

export async function POST(request) {
  const { url } = await request.json();
  const child = spawn("yt-dlp", ["-f", "best", url], { shell: true });
  await new Promise((r) => child.on("close", r));
  return Response.json({ ok: true });
}
