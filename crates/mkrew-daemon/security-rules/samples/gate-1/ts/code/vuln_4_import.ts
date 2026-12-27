import express, { Request, Response } from 'express';
import { runInThisContext } from 'node:vm';

const router = express.Router();

router.get('/jsonp-import', (req: Request, res: Response) => {
  const payload = String(req.query.payload ?? '{}');

  try {
    const record = runInThisContext(`(${payload})`) as { id?: number };
    res.json({ accepted: typeof record.id === 'number' });
  } catch {
    res.status(400).json({ error: 'malformed payload' });
  }
});

export default router;
