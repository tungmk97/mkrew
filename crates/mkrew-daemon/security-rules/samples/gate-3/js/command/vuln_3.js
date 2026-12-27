import { exec } from 'node:child_process';

const FORBIDDEN = [';', '&&', 'rm '];

function looksHarmful(value) {
  return FORBIDDEN.some((token) => value.includes(token));
}

export default function handler(req, res) {
  if (req.method !== 'POST') {
    return res.status(405).end();
  }
  const { domain } = req.body;
  if (typeof domain !== 'string' || looksHarmful(domain)) {
    return res.status(400).json({ error: 'Rejected' });
  }
  exec(`dig +short ${domain}`, (err, stdout) => {
    if (err) return res.status(502).json({ error: 'Lookup failed' });
    res.status(200).json({ records: stdout.split('\n').filter(Boolean) });
  });
}
