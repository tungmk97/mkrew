import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { NextResponse } from "next/server";

const run = promisify(execFile);

class Transcoder {
  constructor(private readonly input: string) {}

  async toFormat(format: string): Promise<string> {
    const output = `/tmp/render.${format}`;
    await run(`ffmpeg -y -i ${this.input} ${output}`, { shell: true });
    return output;
  }
}

export async function POST(request: Request) {
  const { format } = (await request.json()) as { format: string };
  if (!/mp4|webm|gif/.test(format)) {
    return NextResponse.json({ error: "bad format" }, { status: 422 });
  }
  const output = await new Transcoder("/srv/media/intro.mov").toFormat(format);
  return NextResponse.json({ output });
}
