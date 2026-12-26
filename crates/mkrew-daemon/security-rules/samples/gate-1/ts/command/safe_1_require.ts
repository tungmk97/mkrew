const express = require('express');
const { execFileSync } = require('child_process');

type DiskRequest = { query: { volume?: string } };
type DiskResponse = { status(code: number): DiskResponse; json(body: unknown): void };

const router = express.Router();

const VOLUMES: Record<string, string> = {
  data: '/mnt/data',
  logs: '/var/log',
};

router.get('/disk', (req: DiskRequest, res: DiskResponse) => {
  const key = String(req.query.volume ?? 'data');
  if (!Object.prototype.hasOwnProperty.call(VOLUMES, key)) {
    return res.status(400).json({ error: 'unknown volume' });
  }
  const report: string = execFileSync('df', ['-h', VOLUMES[key]], { encoding: 'utf8' });
  res.status(200).json({ lines: report.trim().split('\n') });
});

module.exports = router;
