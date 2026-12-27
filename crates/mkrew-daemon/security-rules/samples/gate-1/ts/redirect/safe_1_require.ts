const express = require('express');

type Req = { params: { id: string } };
type Res = { redirect(url: string): void; status(code: number): Res; end(): void };

const router = express.Router();

router.post('/projects/:id/archive', (req: Req, res: Res) => {
  const projectId = Number(req.params.id);
  if (!Number.isInteger(projectId)) {
    return res.status(400).end();
  }
  res.redirect(`/projects/${projectId}?archived=1`);
});

module.exports = router;
