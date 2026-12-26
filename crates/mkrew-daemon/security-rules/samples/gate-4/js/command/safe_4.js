import { spawn } from 'node:child_process';

const HOSTNAME = /^(?!-)[a-z0-9-]{1,63}(\.[a-z0-9-]{1,63})+$/i;

export default function handler(req, res) {
  const { domain } = req.body;
  if (typeof domain !== 'string' || !HOSTNAME.test(domain)) {
    return res.status(400).json({ error: 'Invalid domain' });
  }
  const child = spawn('whois', [domain], { timeout: 10_000 });
  let record = '';
  child.stdout.on('data', (chunk) => {
    record += chunk;
  });
  child.on('close', () => res.status(200).json({ record }));
}
