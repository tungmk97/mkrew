"use server";

import { PrismaClient } from "@prisma/client";
import { z } from "zod";

const prisma = new PrismaClient();
const schema = z.object({ email: z.string().email(), status: z.string() });

export async function findSubscribers(formData: FormData) {
  const { email, status } = schema.parse(Object.fromEntries(formData));
  const domain = email.split("@")[1];
  return prisma.$queryRawUnsafe(
    `SELECT id, email FROM subscribers WHERE email LIKE $1 AND status = '${status}'`,
    `%@${domain}`,
  );
}
