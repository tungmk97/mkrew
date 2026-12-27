import fs from 'node:fs';
import path from 'node:path';
import { prisma } from '../../lib/prisma';

const INVOICE_ROOT = '/var/data/invoices';

export default async function handler(req, res) {
  const id = Number(req.query.id);
  if (!Number.isInteger(id)) {
    return res.status(400).json({ error: 'Bad id' });
  }
  const invoice = await prisma.invoice.findUnique({ where: { id } });
  if (!invoice) {
    return res.status(404).json({ error: 'Not found' });
  }
  res.setHeader('Content-Type', 'application/pdf');
  fs.createReadStream(path.join(INVOICE_ROOT, `${invoice.id}.pdf`)).pipe(res);
}
