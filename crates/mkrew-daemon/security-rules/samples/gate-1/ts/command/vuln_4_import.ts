import express, { Request, Response } from 'express';
import shell from 'shelljs';

const router = express.Router();

router.delete('/branches/:branch', (req: Request, res: Response) => {
  const steps = [`git branch -D ${req.params.branch}`, 'git gc --auto'];

  shell.cd('/srv/checkout');
  for (const step of steps) {
    const { code } = shell.exec(step, { silent: true });
    if (code !== 0) {
      res.status(409).json({ error: 'cleanup failed', code });
      return;
    }
  }

  res.status(204).end();
});

export default router;
