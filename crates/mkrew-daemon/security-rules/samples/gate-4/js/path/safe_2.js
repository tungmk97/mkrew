import fs from 'node:fs';
import path from 'node:path';
import { db } from '@/lib/db';

export default async function handler(req, res) {
  const report = await db.report.findUnique({ where: { id: Number(req.query.id) || 0 } });
  if (!report) {
    return res.status(404).json({ error: 'Missing report' });
  }
  res.setHeader('Content-Type', 'text/csv');
  fs.createReadStream(path.join('/srv/exports', `report-${report.id}.csv`)).pipe(res);
}
