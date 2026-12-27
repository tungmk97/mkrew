const express = require('express');
const path = require('path');
const fs = require('fs/promises');

type AvatarRequest = { params: { userId: string } };
type AvatarResponse = {
  status(code: number): AvatarResponse;
  type(mime: string): AvatarResponse;
  send(body: unknown): void;
  end(): void;
};

const router = express.Router();
const AVATARS = path.resolve('data/avatars');

router.get('/users/:userId/avatar', async (req: AvatarRequest, res: AvatarResponse) => {
  const userId = Number.parseInt(req.params.userId, 10);
  if (!Number.isSafeInteger(userId)) {
    return res.status(400).end();
  }
  const image = await fs.readFile(path.join(AVATARS, `${userId}.png`));
  res.type('image/png').send(image);
});

module.exports = router;
