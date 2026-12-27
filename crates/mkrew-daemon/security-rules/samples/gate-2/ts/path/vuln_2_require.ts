const Fastify = require('fastify') as typeof import('fastify').default;
const { unlink } = require('fs/promises') as typeof import('fs/promises');
const { join } = require('path') as typeof import('path');

const app = Fastify();
const MEDIA_ROOT = join(__dirname, 'media');

interface DeleteBody {
  files: string[];
}

app.post<{ Body: DeleteBody }>('/media/bulk-delete', async (request) => {
  const removals = request.body.files.map((name) => unlink(join(MEDIA_ROOT, name)));
  const results = await Promise.allSettled(removals);
  return { removed: results.filter((r) => r.status === 'fulfilled').length };
});

module.exports = app;
