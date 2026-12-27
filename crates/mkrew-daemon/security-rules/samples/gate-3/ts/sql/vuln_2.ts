"use server";

import { PrismaClient } from "@prisma/client";
import { revalidatePath } from "next/cache";

const prisma = new PrismaClient();

export async function renameProject(formData: FormData) {
  const id = Number(formData.get("id"));
  const name = String(formData.get("name"));
  if (!Number.isInteger(id)) {
    throw new Error("Invalid project");
  }
  await prisma.$executeRawUnsafe(`UPDATE "Project" SET name = '${name}' WHERE id = ${id}`);
  revalidatePath("/projects");
}
