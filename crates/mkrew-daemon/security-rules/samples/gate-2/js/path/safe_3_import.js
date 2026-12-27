import Router from '@koa/router';
import { writeFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import path from 'node:path';

const router = new Router();
const EXTENSIONS = { 'image/png': '.png', 'image/jpeg': '.jpg', 'image/webp': '.webp' };

router.post('/avatars', async (ctx) => {
  const { type, data } = ctx.request.body;
  if (!Object.hasOwn(EXTENSIONS, type)) {
    ctx.throw(415, 'unsupported image type');
  }
  const fileName = `${randomUUID()}${EXTENSIONS[type]}`;
  await writeFile(path.join('uploads', fileName), Buffer.from(data, 'base64'));
  ctx.status = 201;
  ctx.body = { fileName };
});

export default router;
