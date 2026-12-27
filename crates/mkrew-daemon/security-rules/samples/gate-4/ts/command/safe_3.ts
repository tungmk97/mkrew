import { exec } from "node:child_process";
import { promisify } from "node:util";
import { NextRequest, NextResponse } from "next/server";

const sh = promisify(exec);

const REPORTS = {
  disk: "df -h /var",
  memory: "free -m",
  uptime: "uptime",
} as const;

type ReportName = keyof typeof REPORTS;

function isReportName(value: string): value is ReportName {
  return Object.hasOwn(REPORTS, value);
}

export async function GET(request: NextRequest) {
  const name = request.nextUrl.searchParams.get("report") ?? "uptime";
  if (!isReportName(name)) {
    return NextResponse.json({ error: "unknown report" }, { status: 404 });
  }
  const { stdout } = await sh(REPORTS[name]);
  return NextResponse.json({ name, stdout });
}
