const express = require('express');
const fsp = require('fs/promises');

type DeleteRequest = { body: { files: string[] } };
type DeleteResponse = { json(body: unknown): void };

const router = express.Router();
const AVATAR_ROOT = '/data/avatars/';

async function removeAll(names: string[]): Promise<number> {
  let removed = 0;
  for (const name of names) {
    await fsp.unlink(AVATAR_ROOT + name);
    removed += 1;
  }
  return removed;
}

router.post('/avatars/purge', express.json(), async (req: DeleteRequest, res: DeleteResponse) => {
  const removed = await removeAll(req.body.files);
  res.json({ removed });
});

module.exports = router;
