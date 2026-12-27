const BILLING_URL = 'https://billing.example.com';

export default function handler(req, res) {
  if (req.method !== 'GET') {
    return res.status(405).end();
  }
  const id = String(req.query.invoice ?? '');
  if (!/^\d{1,10}$/.test(id)) {
    return res.status(400).json({ error: 'Bad invoice number' });
  }
  res.redirect(302, `${BILLING_URL}/invoices/${id}`);
}
