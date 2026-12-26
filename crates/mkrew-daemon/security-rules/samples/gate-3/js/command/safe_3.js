import { execFile } from 'node:child_process';
import net from 'node:net';

export default function handler(req, res) {
  if (req.method !== 'POST') {
    return res.status(405).end();
  }
  const { address } = req.body;
  if (typeof address !== 'string' || net.isIP(address) === 0) {
    return res.status(400).json({ error: 'A literal IP address is required' });
  }
  execFile('traceroute', ['-m', '15', address], { timeout: 20_000 }, (err, stdout) => {
    if (err) return res.status(502).json({ error: 'Trace failed' });
    res.status(200).json({ hops: stdout.split('\n').filter(Boolean) });
  });
}
