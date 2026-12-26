import { sql } from '@/lib/postgres';

export default async function OrdersPage({ params, searchParams }) {
  const { customerId } = await params;
  const { sort = 'created_at' } = await searchParams;

  const orders = await sql.query(
    `SELECT id, total, created_at FROM orders WHERE customer_id = $1 ORDER BY ${sort} DESC`,
    [customerId],
  );

  return (
    <ul>
      {orders.rows.map((order) => (
        <li key={order.id}>
          #{order.id}: {order.total}
        </li>
      ))}
    </ul>
  );
}
