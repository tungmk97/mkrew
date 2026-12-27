import { NextRequest, NextResponse } from 'next/server';
import { readFile } from 'node:fs/promises';
import path from 'node:path';

const TEMPLATE_DIR = path.join(process.cwd(), 'email-templates');

class TemplateStore {
  constructor(private readonly root: string) {}

  load(name: string) {
    return readFile(path.resolve(this.root, name), 'utf8');
  }
}

const store = new TemplateStore(TEMPLATE_DIR);

export async function POST(request: NextRequest) {
  const { template } = (await request.json()) as { template: string };
  const source = await store.load(template);
  return NextResponse.json({ source });
}
