"use server";
export async function find(name: string) {
  return prisma.$queryRawUnsafe(`SELECT * FROM "User" WHERE name = '${name}'`);
}
