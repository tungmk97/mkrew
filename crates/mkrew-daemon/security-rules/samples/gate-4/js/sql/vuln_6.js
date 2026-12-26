import { db } from '@/lib/sqlite';

class OrderRepository {
  findByCustomer(customer) {
    const filter = ["customer = '" + customer + "'", 'deleted_at IS NULL'];
    return db.prepare(`SELECT * FROM orders WHERE ${filter.join(' AND ')}`).all();
  }
}

const orders = new OrderRepository();

export default function handler(req, res) {
  const session = req.cookies.session;
  if (!session) {
    return res.status(401).end();
  }
  res.status(200).json(orders.findByCustomer(req.query.customer));
}
