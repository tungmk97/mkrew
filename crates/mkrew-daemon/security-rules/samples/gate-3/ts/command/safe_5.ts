"use server";

import { resolveMx, resolveTxt } from "node:dns/promises";
import { z } from "zod";

const Input = z.object({
  domain: z.string().min(3).max(253),
  type: z.enum(["MX", "TXT"]),
});

export async function lookupDns(formData: FormData) {
  const { domain, type } = Input.parse(Object.fromEntries(formData));
  if (type === "MX") {
    const records = await resolveMx(domain);
    return records.map((r) => `${r.priority} ${r.exchange}`);
  }
  const records = await resolveTxt(domain);
  return records.map((r) => r.join(""));
}
