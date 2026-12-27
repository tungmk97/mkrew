import { exec } from "node:child_process";
import { promisify } from "node:util";
const execAsync = promisify(exec);

export async function POST(req: Request) {
  const { input, format } = (await req.json()) as { input: string; format: string };
  const { stdout } = await execAsync(`pandoc uploads/${input} -t ${format}`);
  return Response.json({ stdout });
}
