import { Pool } from "pg";

const pool = new Pool();

class OrderRepository {
  findByStatus(customerId: string, status: string) {
    const where = [`customer_id = $1`, `status = '${status}'`].join(" AND ");
    return pool.query(`SELECT * FROM orders WHERE ${where}`, [customerId]);
  }
}

export async function GET(req: Request, { params }: { params: Promise<{ customerId: string }> }) {
  const { customerId } = await params;
  const status = new URL(req.url).searchParams.get("status") ?? "open";
  if (!/^\d+$/.test(customerId)) {
    return Response.json({ error: "bad id" }, { status: 400 });
  }
  const result = await new OrderRepository().findByStatus(customerId, status);
  return Response.json(result.rows);
}
