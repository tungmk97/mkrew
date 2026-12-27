import axios from 'axios';

const crm = axios.create({
  baseURL: 'https://crm.acme.com/api',
  timeout: 5000,
  headers: { Authorization: `Bearer ${process.env.CRM_TOKEN}` },
});

export default async function handler(req, res) {
  const { customerId } = req.query;
  if (!/^\d+$/.test(customerId)) {
    return res.status(400).json({ error: 'Invalid customer' });
  }
  try {
    const { data } = await crm.get(`/customers/${customerId}`);
    res.status(200).json(data);
  } catch {
    res.status(502).json({ error: 'CRM unavailable' });
  }
}
