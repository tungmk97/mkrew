import type { NextApiRequest, NextApiResponse } from 'next';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';

const DRAFTS = path.join(process.cwd(), '.drafts');

export default async function handler(req: NextApiRequest, res: NextApiResponse) {
  const documentId = Number(req.query.id);
  if (!Number.isInteger(documentId) || documentId <= 0) {
    return res.status(400).json({ error: 'invalid id' });
  }
  const payload = JSON.stringify({ body: req.body.body, savedAt: Date.now() });
  await writeFile(path.join(DRAFTS, `draft-${documentId}.json`), payload);
  res.status(200).json({ ok: true });
}
