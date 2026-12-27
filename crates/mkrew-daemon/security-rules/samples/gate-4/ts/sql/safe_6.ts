import { NextRequest, NextResponse } from "next/server";
import { Prisma, PrismaClient } from "@prisma/client";

const prisma = new PrismaClient();

export async function GET(request: NextRequest) {
  const region = request.nextUrl.searchParams.get("region");
  const year = request.nextUrl.searchParams.get("year");

  const filters: Prisma.Sql[] = [Prisma.sql`1 = 1`];
  if (region) filters.push(Prisma.sql`region = ${region}`);
  if (year) filters.push(Prisma.sql`year = ${Number(year)}`);

  const rows = await prisma.$queryRaw(
    Prisma.sql`SELECT region, SUM(total) AS total FROM sales WHERE ${Prisma.join(filters, " AND ")} GROUP BY region`,
  );
  return NextResponse.json(rows);
}
