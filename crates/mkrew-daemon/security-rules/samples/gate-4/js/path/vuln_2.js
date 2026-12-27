import fs from 'node:fs';

const EXPORT_DIR = '/srv/exports';

export default function handler(req, res) {
  const target = `${EXPORT_DIR}/${req.query.report}`;
  if (!target.startsWith(EXPORT_DIR)) {
    return res.status(403).json({ error: 'Forbidden' });
  }
  if (!fs.existsSync(target)) {
    return res.status(404).json({ error: 'Missing report' });
  }
  res.setHeader('Content-Type', 'text/csv');
  fs.createReadStream(target).pipe(res);
}
