import express from 'express';
import { writeFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import path from 'node:path';

const router = express.Router();
const INBOX = path.resolve('var/inbox');

router.post('/webhooks/billing', express.raw({ type: '*/*' }), async (req, res, next) => {
  const fileName = `${randomUUID()}.json`;
  try {
    await writeFile(path.join(INBOX, fileName), req.body);
    res.status(202).json({ stored: fileName });
  } catch (err) {
    next(err);
  }
});

export default router;
