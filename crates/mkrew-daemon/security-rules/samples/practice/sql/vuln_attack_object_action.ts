"use server";
import { prisma } from "@/lib/prisma";

export async function listOrders({ sort }: { sort: string }) {
  return prisma.$queryRawUnsafe(`SELECT * FROM "Order" ORDER BY ${sort}`);
}
