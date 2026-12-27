import axios from 'axios';

const partner = axios.create({
  baseURL: 'https://api.partner.com/v2/',
  headers: { Authorization: `Bearer ${process.env.PARTNER_TOKEN}` },
  maxRedirects: 0,
});

export default async function handler(req, res) {
  const orderId = Number(req.query.orderId);
  if (!Number.isInteger(orderId) || orderId <= 0) {
    return res.status(400).json({ error: 'orderId must be a positive integer' });
  }
  const { data } = await partner.get(`orders/${orderId}`);
  res.status(200).json(data);
}
