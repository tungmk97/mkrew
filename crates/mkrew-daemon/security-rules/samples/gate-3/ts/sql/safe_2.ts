"use server";

import { PrismaClient } from "@prisma/client";
import { revalidatePath } from "next/cache";

const prisma = new PrismaClient();

export async function renameProject(formData: FormData) {
  const id = Number(formData.get("id"));
  const name = String(formData.get("name")).trim();
  if (!Number.isInteger(id) || name.length === 0) {
    throw new Error("Invalid input");
  }
  await prisma.$executeRaw`UPDATE "Project" SET name = ${name} WHERE id = ${id}`;
  revalidatePath("/projects");
}
