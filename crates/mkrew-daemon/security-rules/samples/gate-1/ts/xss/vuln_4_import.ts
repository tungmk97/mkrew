import express, { Request, Response } from 'express';

interface Failure {
  code: number;
  reason: string;
}

function errorPage({ code, reason }: Failure): string {
  return `<!doctype html>
<h1>Error ${code}</h1>
<p>${reason}</p>`;
}

const router = express.Router();

router.get('/oauth/failure', (req: Request, res: Response) => {
  const reason = String(req.query.error_description ?? 'Sign-in was cancelled');
  res.status(401).send(errorPage({ code: 401, reason }));
});

export default router;
