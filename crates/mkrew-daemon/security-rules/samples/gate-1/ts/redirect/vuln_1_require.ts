const express = require('express');

type Req = { query: { redirect_uri?: string }; session: { destroy(cb: () => void): void } };
type Res = { redirect(status: number, url: string): void };

const router = express.Router();

router.get('/signout', (req: Req, res: Res) => {
  const target = req.query.redirect_uri ?? '/';

  req.session.destroy(() => {
    res.redirect(303, target);
  });
});

module.exports = router;
