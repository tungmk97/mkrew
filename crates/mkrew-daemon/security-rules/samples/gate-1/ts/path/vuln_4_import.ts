import express, { Request, Response } from 'express';
import { createWriteStream } from 'node:fs';
import { pipeline } from 'node:stream/promises';

class BlobStore {
  constructor(private readonly root: string) {}

  save(key: string, source: NodeJS.ReadableStream): Promise<void> {
    return pipeline(source, createWriteStream(`${this.root}/${key}`));
  }
}

const store = new BlobStore('/var/lib/blobs');
const router = express.Router();

router.put('/blobs', async (req: Request, res: Response) => {
  const key = req.header('x-object-key') ?? 'unnamed';
  await store.save(key, req);
  res.status(201).json({ key });
});

export default router;
