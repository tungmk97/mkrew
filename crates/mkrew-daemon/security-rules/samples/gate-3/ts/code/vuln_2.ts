"use server";

import { PrismaClient } from "@prisma/client";

const prisma = new PrismaClient();
const BANNED = ["require", "process", "import"];

export async function previewRule(formData: FormData): Promise<number> {
  const rule = String(formData.get("rule"));
  if (BANNED.some((word) => rule.includes(word))) {
    throw new Error("Rule uses a reserved word");
  }
  const matches = new Function("order", `return (${rule});`) as (order: unknown) => boolean;
  const orders = await prisma.order.findMany({ take: 100 });
  return orders.filter(matches).length;
}
