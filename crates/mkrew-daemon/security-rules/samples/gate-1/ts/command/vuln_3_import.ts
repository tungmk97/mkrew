import { NextRequest, NextResponse } from 'next/server';
import { exec } from 'node:child_process';
import { promisify } from 'node:util';

const execAsync = promisify(exec);

interface ConvertOptions {
  format: string;
  dpi: number;
}

async function rasterize({ format, dpi }: ConvertOptions): Promise<string> {
  const output = `/tmp/invoice.${Date.now()}`;
  await execAsync(`pdftoppm -r ${dpi} -${format} /srv/invoices/latest.pdf ${output}`);
  return output;
}

export async function POST(request: NextRequest) {
  const payload = (await request.json()) as Partial<ConvertOptions>;
  const output = await rasterize({ format: payload.format ?? 'png', dpi: 150 });
  return NextResponse.json({ output }, { status: 201 });
}
