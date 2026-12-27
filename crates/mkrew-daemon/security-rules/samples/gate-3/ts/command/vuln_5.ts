"use server";

import { exec } from "node:child_process";
import { promisify } from "node:util";

const sh = promisify(exec);

type LookupState = { records: string; error?: string };

function buildLookup(domain: string, type: string): string {
  return `dig +short ${type} ${domain}`;
}

export async function lookupDns(_prev: LookupState, formData: FormData): Promise<LookupState> {
  const domain = formData.get("domain") as string;
  const type = formData.get("type") as string;
  if (!["A", "MX", "TXT"].includes(type)) {
    return { records: "", error: "Unsupported record type" };
  }
  const { stdout } = await sh(buildLookup(domain, type));
  return { records: stdout };
}
