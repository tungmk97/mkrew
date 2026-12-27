import fs from 'node:fs';
import path from 'node:path';

const INVOICE_ROOT = '/var/data/invoices';

export default function handler(req, res) {
  const { account, document } = req.query;

  if (!/^\d+$/.test(account)) {
    return res.status(400).json({ error: 'Bad account' });
  }

  const target = path.join(INVOICE_ROOT, account, String(document));
  if (!fs.existsSync(target)) {
    return res.status(404).json({ error: 'Not found' });
  }
  res.setHeader('Content-Type', 'application/pdf');
  fs.createReadStream(target).pipe(res);
}
