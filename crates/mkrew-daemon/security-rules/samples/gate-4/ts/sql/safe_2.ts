"use server";

import { PrismaClient } from "@prisma/client";
import { z } from "zod";

const prisma = new PrismaClient();
const schema = z.object({ domain: z.string().min(3), status: z.enum(["active", "paused"]) });

export async function findSubscribers(formData: FormData) {
  const { domain, status } = schema.parse(Object.fromEntries(formData));
  const pattern = `%@${domain}`;
  return prisma.$queryRaw<{ id: number; email: string }[]>`
    SELECT id, email FROM subscribers
    WHERE email LIKE ${pattern} AND status = ${status}
  `;
}
