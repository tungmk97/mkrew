import Router from '@koa/router';
import { createWriteStream } from 'node:fs';
import { pipeline } from 'node:stream/promises';
import path from 'node:path';

const router = new Router();
const INBOX = path.resolve('inbox');

router.post('/upload', async (ctx) => {
  const originalName = ctx.get('x-file-name') || 'upload.bin';
  const destination = path.join(INBOX, decodeURIComponent(originalName));
  await pipeline(ctx.req, createWriteStream(destination));
  ctx.status = 201;
  ctx.body = { stored: true };
});

export default router;
