import express, { Request, Response } from 'express';
import { spawn } from 'node:child_process';

const router = express.Router();

router.post('/documents/word-count', express.text({ limit: '1mb' }), (req: Request, res: Response) => {
  const counter = spawn('wc', ['-w']);
  const chunks: Buffer[] = [];

  counter.stdout.on('data', (chunk: Buffer) => chunks.push(chunk));
  counter.on('close', (code) => {
    if (code !== 0) {
      res.status(500).json({ error: 'count failed' });
      return;
    }
    res.json({ words: Number(Buffer.concat(chunks).toString().trim()) });
  });

  counter.stdin.end(String(req.body));
});

export default router;
