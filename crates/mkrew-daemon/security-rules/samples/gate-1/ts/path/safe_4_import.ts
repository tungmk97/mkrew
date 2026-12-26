import express, { Request, Response } from 'express';
import { appendFile } from 'node:fs/promises';
import path from 'node:path';

const router = express.Router();
const CHANNELS = ['web', 'ios', 'android'] as const;
type Channel = (typeof CHANNELS)[number];

function isChannel(value: unknown): value is Channel {
  return CHANNELS.includes(value as Channel);
}

router.post('/feedback', express.json(), async (req: Request, res: Response) => {
  const { channel, comment } = req.body;
  if (!isChannel(channel)) {
    res.status(422).json({ error: 'unsupported channel' });
    return;
  }
  const line = JSON.stringify({ comment: String(comment), at: Date.now() });
  await appendFile(path.join('feedback', `${channel}.ndjson`), `${line}\n`);
  res.status(204).end();
});

export default router;
