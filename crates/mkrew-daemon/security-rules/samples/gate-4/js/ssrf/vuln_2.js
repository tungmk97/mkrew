import axios from 'axios';

const TRUSTED_PREFIX = 'https://api.partner.com';

export default async function handler(req, res) {
  const { endpoint } = req.query;
  if (!String(endpoint).startsWith(TRUSTED_PREFIX)) {
    return res.status(403).json({ error: 'Endpoint not allowed' });
  }
  const { data } = await axios.get(String(endpoint), {
    headers: { Authorization: `Bearer ${process.env.PARTNER_TOKEN}` },
  });
  res.status(200).json({ data });
}
