import { exec } from "child_process";
import { promisify } from "util";
const execAsync = promisify(exec);
export async function POST(request: Request) {
  const { file } = await request.json();
  const { stdout } = await execAsync(`ffmpeg -i ${file} out.mp3`);
  return Response.json({ stdout });
}
