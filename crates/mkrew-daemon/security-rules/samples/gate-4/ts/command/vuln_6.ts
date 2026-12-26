import { exec } from "node:child_process";
import { promisify } from "node:util";
import { NextRequest, NextResponse } from "next/server";

const execAsync = promisify(exec);

class BackupJob {
  constructor(private readonly database: string, private readonly label: string) {}

  async start(): Promise<string> {
    const target = `/var/backups/${this.label}.sql`;
    await execAsync(`pg_dump ${this.database} > ${target}`);
    return target;
  }
}

export async function POST(request: NextRequest) {
  const form = await request.formData();
  const label = String(form.get("label"));
  if (label.includes("..") || label.includes("/")) {
    console.warn("suspicious backup label", label);
  }
  const file = await new BackupJob("app_production", label).start();
  return NextResponse.json({ file });
}
