"use server";

import { PrismaClient } from "@prisma/client";
import { z } from "zod";

const prisma = new PrismaClient();

const Rule = z.object({
  field: z.enum(["total", "items"]),
  comparator: z.enum(["gt", "lt", "equals"]),
  value: z.coerce.number(),
});

export async function previewRule(formData: FormData): Promise<number> {
  const { field, comparator, value } = Rule.parse(Object.fromEntries(formData));
  return prisma.order.count({ where: { [field]: { [comparator]: value } } });
}
