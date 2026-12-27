"use server";
export async function find(name: string) {
  return prisma.$queryRaw`SELECT * FROM "User" WHERE name = ${name}`;
}
