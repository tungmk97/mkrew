import { NextRequest, NextResponse } from "next/server";
import { Pool } from "pg";

const pool = new Pool();

class ReportQuery {
  private clauses: string[] = [];

  where(column: string, value: string): this {
    this.clauses.push(`${column} = '${value}'`);
    return this;
  }

  toSql(): string {
    return `SELECT region, SUM(total) AS total FROM sales WHERE ${this.clauses.join(" AND ")} GROUP BY region`;
  }
}

export async function GET(request: NextRequest) {
  const year = Number(request.nextUrl.searchParams.get("year"));
  const region = request.nextUrl.searchParams.get("region") ?? "emea";
  if (!Number.isInteger(year)) {
    return NextResponse.json({ error: "year must be a number" }, { status: 400 });
  }
  const query = new ReportQuery().where("year", String(year)).where("region", region);
  const { rows } = await pool.query(query.toSql());
  return NextResponse.json(rows);
}
