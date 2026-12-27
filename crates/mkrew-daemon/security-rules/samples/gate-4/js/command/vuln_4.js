import { exec } from 'child_process';

const DOMAIN_PATTERN = /[a-z0-9-]+\.[a-z]{2,}/i;

export default function handler(req, res) {
  if (req.method !== 'POST') {
    return res.status(405).end();
  }
  const { domain } = req.body;
  if (!DOMAIN_PATTERN.test(domain)) {
    return res.status(400).json({ error: 'Invalid domain' });
  }
  exec(`whois ${domain}`, { timeout: 10_000 }, (err, stdout) => {
    if (err) {
      return res.status(500).json({ error: 'Lookup failed' });
    }
    res.status(200).json({ record: stdout });
  });
}
