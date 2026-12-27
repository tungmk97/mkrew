import { execFile } from "node:child_process";
import { promisify } from "node:util";
const run = promisify(execFile);

export async function POST(req: Request) {
  const { width } = await req.json();
  const { stdout } = await run("convert", ["in.png", "-resize", `${Number(width)}`, "out.png"]);
  return Response.json({ stdout });
}
