import express, { Request, Response } from 'express';

const router = express.Router();
const DATE_KEYS = new Set(['createdAt', 'updatedAt']);

function reviveDates(key: string, value: unknown): unknown {
  return DATE_KEYS.has(key) && typeof value === 'string' ? new Date(value) : value;
}

router.post('/imports', express.text({ type: '*/*' }), (req: Request, res: Response) => {
  try {
    const documents = JSON.parse(req.body, reviveDates) as unknown[];
    res.json({ count: Array.isArray(documents) ? documents.length : 1 });
  } catch {
    res.status(400).json({ error: 'invalid JSON' });
  }
});

export default router;
