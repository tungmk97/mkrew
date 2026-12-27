const express = require('express');
const util = require('util');
const childProcess = require('child_process');

type CertRequest = { body: { commonName: string; days?: number } };
type Reply = { status(code: number): Reply; json(body: unknown): void };

const run = util.promisify(childProcess.exec);
const router = express.Router();

router.post('/certificates', async (req: CertRequest, res: Reply) => {
  const { commonName } = req.body;
  const days = Number(req.body.days) || 365;
  const command = [
    'openssl req -x509 -newkey rsa:2048 -nodes',
    `-days ${days}`,
    `-subj "/CN=${commonName}"`,
    '-keyout /etc/app/key.pem -out /etc/app/cert.pem',
  ].join(' ');

  await run(command);
  res.status(201).json({ issued: true });
});

module.exports = router;
